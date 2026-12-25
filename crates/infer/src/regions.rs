use std::path::Path;

use sift_model::package::Device;
use sift_model::reading_package::{ReadingPackage, ReadingReference};
use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;
use sift_sched::pool::{Alongside, alongside, cores};

use crate::fitting::{PixelBounds, fitted, resampled};
use crate::patches::{PatchBatch, PatchGrid, Patched, Raster};
use crate::prompting::{MOST_ROWS_WRITING, PromptBatch, PromptRow, ReaderPrompt, ReadingAsk, RowsWriting, end_token};
use crate::reader_engines::{EnginePart, ReaderBoxes};
use crate::session::decoding::{Decoding, DecodingSizes, ReaderFiles, ReaderRoute, TokensFed, Viewing, WordsChosen};
use crate::session::rungs::{context_of, engine_rung};
use crate::session::{Breakdown, Runtime};

pub const REFERENCE_WORDS: usize = 16;
const NO_END: i64 = -1;
const PICTURE_HANDS: &str = "sift-model-pictures";

pub struct RegionAsked<'a> {
    pub raster: Raster<'a>,
    pub ask: ReadingAsk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderBatching {
    pub rows: usize,
    pub sight_rows: usize,
    pub prompt_rows: usize,
    pub room: usize,
    pub hands: usize,
}

impl ReaderBatching {
    #[must_use]
    pub const fn whole(room: usize) -> Self {
        Self { rows: MOST_ROWS_WRITING, sight_rows: MOST_ROWS_WRITING, prompt_rows: MOST_ROWS_WRITING, room, hands: 1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderSettings {
    pub grid: PatchGrid,
    pub bounds: PixelBounds,
    pub hidden: usize,
    pub layers: usize,
    pub most_tokens: usize,
    pub batching: ReaderBatching,
}

pub struct RegionReader {
    viewing: Viewing,
    decoding: Decoding,
    tokens: Tokens,
    settings: ReaderSettings,
}

fn wide(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn settings_of(package: &ReadingPackage, batching: ReaderBatching) -> ReaderSettings {
    let recipe = package.recipe();
    ReaderSettings {
        grid: PatchGrid { patch: wide(recipe.patch), merge: wide(recipe.merge), side: wide(recipe.side) },
        bounds: PixelBounds { least: wide(recipe.least_pixels), most: wide(recipe.most_pixels) },
        hidden: wide(recipe.hidden),
        layers: wide(recipe.layers),
        most_tokens: wide(recipe.most_words),
        batching,
    }
}

#[must_use]
pub fn work_groups(count: usize, hands: usize) -> Vec<usize> {
    let groups = hands.clamp(1, count.max(1));
    let (each, over) = (count.div_euclid(groups), count.rem_euclid(groups));
    let sizes = (0..groups).map(|group| each.saturating_add(usize::from(group < over)));
    sizes.filter(|size| *size > 0).collect()
}

fn cut(raster: &Raster<'_>, grid: PatchGrid, bounds: PixelBounds) -> Result<Patched, Breakdown> {
    let unfit = || Breakdown::Picture { width: raster.width, height: raster.height };
    let block = grid.patch.saturating_mul(grid.merge);
    let [height, width] = fitted(raster.height, raster.width, block, bounds).ok_or_else(unfit)?;
    let pixels = resampled(raster, height, width);
    Patched::cut(&Raster { height, width, pixels: &pixels }, grid).ok_or_else(unfit)
}

fn prepared(regions: &[RegionAsked<'_>], settings: &ReaderSettings) -> Result<Vec<Patched>, Breakdown> {
    let (grid, bounds) = (settings.grid, settings.bounds);
    let all = |group: &[RegionAsked<'_>]| -> Result<Vec<Patched>, Breakdown> {
        group.iter().map(|region| cut(&region.raster, grid, bounds)).collect()
    };
    let mut sizes = work_groups(regions.len(), settings.batching.hands).into_iter();
    let (own, mut left) = regions.split_at(sizes.next().unwrap_or(0).min(regions.len()));
    let shared = sizes.map(|size| {
        let (group, rest) = left.split_at(size.min(left.len()));
        left = rest;
        move || all(group)
    });
    let Alongside { jobs, main } = alongside(PICTURE_HANDS, shared.collect(), |_refused| all(own));
    let mut cut = main?;
    for group in jobs {
        cut.extend(group.map_err(Breakdown::Unprepared)??);
    }
    Ok(cut)
}

impl RegionReader {
    pub fn open(
        runtime: &Runtime,
        files: &ReaderFiles<'_>,
        tokens: Tokens,
        settings: ReaderSettings,
    ) -> Result<Self, Breakdown> {
        let viewing = Viewing::open(runtime, files.sight, files.route)?;
        let batching = settings.batching;
        let sizes = DecodingSizes { layers: settings.layers, room: batching.room, prompt_rows: batching.prompt_rows };
        let decoding = Decoding::open(runtime, files, sizes)?;
        Ok(Self { viewing, decoding, tokens, settings })
    }

    pub fn of(
        runtime: &Runtime,
        package: &ReadingPackage,
        device: Device,
        batching: ReaderBatching,
    ) -> Result<Self, Breakdown> {
        let tokens = Tokens::load(package.tokenizer(), package.recipe().most_words).map_err(Breakdown::Unrecorded)?;
        let pieces = package.files(device);
        let files = ReaderFiles {
            decoder: &pieces.decoder,
            prompter: None,
            join: &pieces.join,
            stack: &pieces.stack,
            blank: &pieces.blank,
            sight: &pieces.sight,
            route: ReaderRoute::Processor,
        };
        Self::open(runtime, &files, tokens, settings_of(package, batching))
    }

    pub fn on_engines(runtime: &Runtime, package: &ReadingPackage, rung: &Path) -> Result<Self, Breakdown> {
        let held = engine_rung(runtime, rung)?;
        let boxes = ReaderBoxes::of(package.recipe(), held.rows);
        if held.tokens < boxes.prompt {
            let what =
                format!("says prompts of {} tokens, where one of this model has up to {}", held.tokens, boxes.prompt);
            return Err(Breakdown::Unrecorded(Unfit::Record(what)));
        }
        let batching = ReaderBatching {
            rows: wide(boxes.rows),
            sight_rows: wide(boxes.pictures),
            prompt_rows: wide(boxes.prompt_rows),
            room: wide(boxes.room),
            hands: cores(),
        };
        let tokens = Tokens::load(package.tokenizer(), package.recipe().most_words).map_err(Breakdown::Unrecorded)?;
        let part = |part: EnginePart| context_of(rung, part.folder());
        let (decoder, prompter, sight) = (part(EnginePart::Step), part(EnginePart::Prompt), part(EnginePart::Sight));
        let (join, stack) = (part(EnginePart::Join), part(EnginePart::Stack));
        let blank = package.files(Device::Gpu).blank;
        let files = ReaderFiles {
            decoder: &decoder,
            prompter: Some(&prompter),
            join: &join,
            stack: &stack,
            blank: &blank,
            sight: &sight,
            route: ReaderRoute::Engine,
        };
        Self::open(runtime, &files, tokens, settings_of(package, batching))
    }

    #[must_use]
    pub fn bounded(mut self, most_words: usize) -> Self {
        self.settings.most_tokens = self.settings.most_tokens.min(most_words);
        self
    }

    pub fn reread(&mut self, reference: &ReadingReference) -> Result<ReadingReference, Breakdown> {
        let pixels = reference.pixels();
        let raster = Raster { height: wide(reference.height), width: wide(reference.width), pixels: &pixels };
        let most = self.settings.most_tokens;
        self.settings.most_tokens = REFERENCE_WORDS;
        let mut sure = Vec::with_capacity(REFERENCE_WORDS);
        let mut hear = |chosen: &WordsChosen| sure.extend(chosen.sure.first().map(|share| f64::from(*share)));
        let written = self.batch_words(&[RegionAsked { raster, ask: ReadingAsk::Text }], NO_END, &mut hear);
        self.settings.most_tokens = most;
        let words = written?.into_iter().next().unwrap_or_default();
        Ok(ReadingReference { height: reference.height, width: reference.width, words, sure })
    }

    pub fn checked(mut self, reference: &ReadingReference) -> Result<Self, Breakdown> {
        let read = self.reread(reference)?;
        reference.unlike(&read).map_or(Ok(self), |word| Err(Breakdown::Misread { word }))
    }

    pub fn read(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<String>, Breakdown> {
        let words = self.words(regions)?;
        words.iter().map(|ids| self.tokens.text(ids).map_err(Breakdown::Unrecorded)).collect()
    }

    pub fn words(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<Vec<u32>>, Breakdown> {
        let end = end_token(&self.tokens).map_err(Breakdown::Unrecorded)?;
        let mut words = Vec::with_capacity(regions.len());
        for batch in regions.chunks(self.settings.batching.rows.clamp(1, MOST_ROWS_WRITING)) {
            words.extend(self.batch_words(batch, end, &mut |_| ())?);
        }
        Ok(words)
    }

    fn batch_words(
        &mut self,
        regions: &[RegionAsked<'_>],
        end: i64,
        hear: &mut dyn FnMut(&WordsChosen),
    ) -> Result<Vec<Vec<u32>>, Breakdown> {
        let cut = prepared(regions, &self.settings)?;
        let mut seen = Vec::with_capacity(cut.len());
        for part in cut.chunks(self.settings.batching.sight_rows.max(1)) {
            seen.extend(self.viewing.look(&PatchBatch::of(part, self.settings.grid))?);
        }
        let merge = self.settings.grid.merge.max(1);
        let row = |region: &RegionAsked<'_>, patches: &Patched| {
            let prompt = ReaderPrompt::of(&self.tokens, region.ask).map_err(Breakdown::Unrecorded)?;
            Ok(prompt.row([patches.rows.div_euclid(merge), patches.columns.div_euclid(merge)]))
        };
        let rows: Vec<PromptRow> =
            regions.iter().zip(&cut).map(|(region, patches)| row(region, patches)).collect::<Result<_, Breakdown>>()?;
        self.written(&rows, &seen, &mut WritingEnd { end, hear })
    }

    fn written(
        &mut self,
        rows: &[PromptRow],
        seen: &[Vec<f32>],
        ending: &mut WritingEnd<'_>,
    ) -> Result<Vec<Vec<u32>>, Breakdown> {
        let prompt = PromptBatch::of(rows, seen, self.settings.hidden);
        let mut writing = RowsWriting::begin(rows, ending.end);
        let first = self.decoding.prompt(&TokensFed::of(&prompt))?;
        (ending.hear)(&first);
        writing.note(&first.ids);
        let mut written = 1;
        while written < self.settings.most_tokens && !writing.done() {
            let step = writing.step(self.settings.hidden);
            let chosen = self.decoding.step(&TokensFed::of(&step))?;
            (ending.hear)(&chosen);
            writing.note(&chosen.ids);
            written = written.saturating_add(1);
        }
        Ok(writing.words())
    }
}

struct WritingEnd<'a> {
    end: i64,
    hear: &'a mut dyn FnMut(&WordsChosen),
}
