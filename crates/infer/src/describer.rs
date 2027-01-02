use std::path::Path;

use sift_core::num::{at, thin};
use sift_model::describing_package::DescribingPackage;
use sift_model::drawn_line::ReferencePage;
use sift_model::package::Device;
use sift_model::reading_package::ReadingReference;
use sift_model::tokens::Tokens;

use crate::asking::{PictureSizing, SeatPrompts};
use crate::batching::ReaderBatching;
use crate::describing::{DESCRIBED_WORDS, DescriberPrompt, laid_by_row};
use crate::fitting::{edged, resampled};
use crate::patches::{PatchBatch, PatchGrid, Patched, Raster};
use crate::prompting::{PLACE_NUMBERS, PromptBatch};
use crate::reader_engines::{DESCRIBED_MOST, ReaderBoxes};
use crate::reader_files::processor_files;
use crate::regions::{ReaderSettings, RegionReader, RungOpening, SeatedParts, seated};
use crate::rounding::Shapes;
use crate::session::decoding::{Decoding, DecodingSizes, TokensFed, WordsChosen};
use crate::session::reseating::{SeatsFilled, begin, fold, reseat};
use crate::session::viewing::Viewing;
use crate::session::{Breakdown, Runtime};

const DESCRIBER_ROOM: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DescriberSizes {
    grid: PatchGrid,
    longest: usize,
    hidden: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DescriptionRead {
    pub words: Vec<u32>,
    pub sure: Vec<f32>,
}

pub struct PictureDescriber {
    viewing: Viewing,
    decoding: Decoding,
    prompt: DescriberPrompt,
    sizes: DescriberSizes,
}

struct PromptMade {
    batch: PromptBatch,
    next: i64,
}

fn word_after(word: i64, place: i64, hidden: usize) -> PromptBatch {
    PromptBatch {
        tokens: 1,
        ids: vec![word],
        features: vec![0.0; hidden],
        pictured: vec![0],
        positions: vec![place; PLACE_NUMBERS],
        real: vec![1],
    }
}

impl PictureDescriber {
    pub fn of(runtime: &Runtime, package: &DescribingPackage, device: Device) -> Result<Self, Breakdown> {
        let recipe = package.recipe();
        let tokens = Tokens::load(package.tokenizer(), recipe.most_words).map_err(Breakdown::Unrecorded)?;
        let pieces = package.files(device);
        let files = processor_files(&pieces);
        let sizes =
            DecodingSizes { layers: at(recipe.layers), room: DESCRIBER_ROOM, prompt_rows: 1, shapes: Shapes::Exact };
        Ok(Self {
            viewing: Viewing::open(runtime, files.sight, files.route)?,
            decoding: Decoding::open(runtime, &files, sizes)?,
            prompt: DescriberPrompt::of(&tokens).map_err(Breakdown::Unrecorded)?,
            sizes: DescriberSizes {
                grid: PatchGrid { patch: at(recipe.patch), merge: at(recipe.merge), side: 0 },
                longest: at(recipe.longest),
                hidden: at(recipe.hidden),
            },
        })
    }

    fn prompted(&mut self, picture: &Raster<'_>) -> Result<PromptMade, Breakdown> {
        let DescriberSizes { grid, longest, hidden } = self.sizes;
        let unfit = || Breakdown::Picture { width: picture.width, height: picture.height };
        let block = grid.patch.saturating_mul(grid.merge);
        let [height, width] = edged(picture.height, picture.width, block, longest).ok_or_else(unfit)?;
        let pixels = resampled(picture, height, width);
        let cut = Patched::cut(&Raster { height, width, pixels: &pixels }, grid).ok_or_else(unfit)?;
        let blocks = [height, width].map(|side| side.checked_div(block).unwrap_or(0));
        let seen = self.viewing.look(&PatchBatch::of(&[cut], grid, Shapes::Exact))?;
        let laid: Vec<Vec<f32>> = seen.iter().map(|features| laid_by_row(features, blocks[1], hidden)).collect();
        let row = self.prompt.row(blocks);
        let batch = PromptBatch::of(std::slice::from_ref(&row), &laid, hidden, Shapes::Exact);
        Ok(PromptMade { batch, next: row.next })
    }

    fn after(&mut self, word: i64, fed: usize, place: i64) -> Result<WordsChosen, Breakdown> {
        if fed > 0 && fed.is_multiple_of(DESCRIBER_ROOM) {
            fold(&mut self.decoding, &[])?;
        }
        self.decoding.step(&TokensFed::of(&word_after(word, place, self.sizes.hidden)))
    }

    pub fn written(&mut self, picture: &Raster<'_>, ends: &[i64], most: usize) -> Result<DescriptionRead, Breakdown> {
        let PromptMade { batch, next } = self.prompted(picture)?;
        let mut read = DescriptionRead::default();
        begin(&mut self.decoding, 1)?;
        let mut chosen =
            reseat(&mut self.decoding, &SeatsFilled { seats: &[0], idle: &[], fed: &TokensFed::of(&batch) })?;
        let mut said = None;
        for (written, place) in (0..most).zip(next.saturating_sub(1)..) {
            if let Some(word) = said {
                chosen = self.after(word, written.saturating_sub(1), place)?;
            }
            said = chosen.ids.first().copied().filter(|word| !ends.contains(word));
            let Some(word) = said else { break };
            read.words.push(u32::try_from(word).unwrap_or(u32::MAX));
            read.sure.extend(chosen.sure.first());
        }
        Ok(read)
    }

    pub fn reread(&mut self) -> Result<ReadingReference, Breakdown> {
        let ReferencePage { height, width, pixels } = DescribingPackage::picture();
        let read = self.written(&Raster { height, width, pixels: &pixels }, &[], DESCRIBED_WORDS)?;
        let sure = read.sure.into_iter().map(f64::from).collect();
        Ok(ReadingReference { height: thin(height), width: thin(width), words: read.words, sure })
    }

    pub fn checked(mut self, reference: &ReadingReference) -> Result<Self, Breakdown> {
        let read = self.reread()?;
        reference.unlike(&read).map_or(Ok(self), |word| Err(Breakdown::Misread { word }))
    }
}

pub fn describing_parts(package: &DescribingPackage, batching: ReaderBatching) -> Result<SeatedParts, Breakdown> {
    let recipe = package.recipe();
    let tokens = Tokens::load(package.tokenizer(), recipe.most_words).map_err(Breakdown::Unrecorded)?;
    let prompt = DescriberPrompt::of(&tokens).map_err(Breakdown::Unrecorded)?;
    let settings = ReaderSettings {
        grid: PatchGrid { patch: at(recipe.patch), merge: at(recipe.merge), side: 0 },
        sizing: PictureSizing::Edged(at(recipe.longest)),
        hidden: at(recipe.hidden),
        layers: at(recipe.layers),
        most_tokens: at(recipe.most_words.min(DESCRIBED_MOST)),
        batching,
    };
    Ok(SeatedParts { tokens, settings, prompts: SeatPrompts::Describer(prompt) })
}

pub fn describing_reader(
    runtime: &Runtime,
    package: &DescribingPackage,
    device: Device,
    batching: ReaderBatching,
) -> Result<RegionReader, Breakdown> {
    seated(runtime, &processor_files(&package.files(device)), describing_parts(package, batching)?)
}

pub fn describing_on_engines(
    runtime: &Runtime,
    package: &DescribingPackage,
    rung: &Path,
) -> Result<RegionReader, Breakdown> {
    let blank = package.files(Device::Gpu).blank;
    let opening = RungOpening { runtime, rung, blank: &blank };
    let boxes = opening.boxes(|rows| ReaderBoxes::describing(package.recipe(), rows))?;
    opening.opened(describing_parts(package, ReaderBatching::on_engines(&boxes, runtime))?)
}
