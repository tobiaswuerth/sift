use sift_model::package::Device;
use sift_model::reading_package::{ReadingPackage, ReadingReference};
use sift_model::tokens::Tokens;

use crate::fitting::{PixelBounds, fitted, resampled};
use crate::patches::{PatchBatch, PatchGrid, Patched, Raster};
use crate::prompting::{MOST_ROWS_WRITING, PromptBatch, PromptRow, ReaderPrompt, ReadingAsk, RowsWriting, end_token};
use crate::session::decoding::{Decoding, ReaderFiles, ReaderRoute, TokensFed, Viewing};
use crate::session::{Breakdown, Runtime};

pub const REFERENCE_WORDS: usize = 16;
const NO_END: i64 = -1;

pub struct RegionAsked<'a> {
    pub raster: Raster<'a>,
    pub ask: ReadingAsk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderSettings {
    pub grid: PatchGrid,
    pub bounds: PixelBounds,
    pub hidden: usize,
    pub layers: usize,
    pub room: usize,
    pub most_tokens: usize,
}

pub struct RegionReader {
    viewing: Viewing,
    decoding: Decoding,
    tokens: Tokens,
    settings: ReaderSettings,
}

impl RegionReader {
    pub fn open(
        runtime: &Runtime,
        files: &ReaderFiles<'_>,
        tokens: Tokens,
        settings: ReaderSettings,
    ) -> Result<Self, Breakdown> {
        let viewing = Viewing::open(runtime, files.sight, files.route)?;
        let decoding = Decoding::open(runtime, files, settings.layers, settings.room)?;
        Ok(Self { viewing, decoding, tokens, settings })
    }

    pub fn of(runtime: &Runtime, package: &ReadingPackage, device: Device, room: usize) -> Result<Self, Breakdown> {
        let recipe = package.recipe();
        let side = |value: u32| usize::try_from(value).unwrap_or(usize::MAX);
        let settings = ReaderSettings {
            grid: PatchGrid { patch: side(recipe.patch), merge: side(recipe.merge), side: side(recipe.side) },
            bounds: PixelBounds { least: side(recipe.least_pixels), most: side(recipe.most_pixels) },
            hidden: side(recipe.hidden),
            layers: side(recipe.layers),
            room,
            most_tokens: side(recipe.most_words),
        };
        let tokens = Tokens::load(package.tokenizer(), recipe.most_words).map_err(Breakdown::Unrecorded)?;
        let pieces = package.files(device);
        let files = ReaderFiles {
            decoder: &pieces.decoder,
            join: &pieces.join,
            blank: &pieces.blank,
            sight: &pieces.sight,
            route: ReaderRoute::Processor,
        };
        Self::open(runtime, &files, tokens, settings)
    }

    pub fn reference_words(&mut self, reference: &ReadingReference) -> Result<Vec<u32>, Breakdown> {
        let side = |value: u32| usize::try_from(value).unwrap_or(usize::MAX);
        let pixels = reference.pixels();
        let raster = Raster { height: side(reference.height), width: side(reference.width), pixels: &pixels };
        let most = self.settings.most_tokens;
        self.settings.most_tokens = REFERENCE_WORDS;
        let written = self.batch_words(&[RegionAsked { raster, ask: ReadingAsk::Text }], NO_END);
        self.settings.most_tokens = most;
        Ok(written?.into_iter().next().unwrap_or_default())
    }

    pub fn checked(mut self, reference: &ReadingReference) -> Result<Self, Breakdown> {
        let written = self.reference_words(reference)?;
        let unlike = written.iter().zip(&reference.words).position(|(one, other)| one != other);
        let shorter = (written.len() != reference.words.len()).then(|| written.len().min(reference.words.len()));
        unlike.or(shorter).map_or(Ok(self), |word| Err(Breakdown::Misread { word }))
    }

    pub fn read(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<String>, Breakdown> {
        let words = self.words(regions)?;
        words.iter().map(|ids| self.tokens.text(ids).map_err(Breakdown::Unrecorded)).collect()
    }

    pub fn words(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<Vec<u32>>, Breakdown> {
        let end = end_token(&self.tokens).map_err(Breakdown::Unrecorded)?;
        let mut words = Vec::with_capacity(regions.len());
        for batch in regions.chunks(MOST_ROWS_WRITING) {
            words.extend(self.batch_words(batch, end)?);
        }
        Ok(words)
    }

    fn batch_words(&mut self, regions: &[RegionAsked<'_>], end: i64) -> Result<Vec<Vec<u32>>, Breakdown> {
        let cut = regions.iter().map(|region| self.cut(&region.raster)).collect::<Result<Vec<Patched>, Breakdown>>()?;
        let seen = self.viewing.look(&PatchBatch::of(&cut, self.settings.grid))?;
        let merge = self.settings.grid.merge.max(1);
        let row = |region: &RegionAsked<'_>, patches: &Patched| {
            let prompt = ReaderPrompt::of(&self.tokens, region.ask).map_err(Breakdown::Unrecorded)?;
            Ok(prompt.row([patches.rows.div_euclid(merge), patches.columns.div_euclid(merge)]))
        };
        let rows: Vec<PromptRow> =
            regions.iter().zip(&cut).map(|(region, patches)| row(region, patches)).collect::<Result<_, Breakdown>>()?;
        self.written(&rows, &seen, end)
    }

    fn cut(&self, raster: &Raster<'_>) -> Result<Patched, Breakdown> {
        let grid = self.settings.grid;
        let unfit = || Breakdown::Picture { width: raster.width, height: raster.height };
        let block = grid.patch.saturating_mul(grid.merge);
        let [height, width] = fitted(raster.height, raster.width, block, self.settings.bounds).ok_or_else(unfit)?;
        let pixels = resampled(raster, height, width);
        Patched::cut(&Raster { height, width, pixels: &pixels }, grid).ok_or_else(unfit)
    }

    fn written(&mut self, rows: &[PromptRow], seen: &[Vec<f32>], end: i64) -> Result<Vec<Vec<u32>>, Breakdown> {
        let prompt = PromptBatch::of(rows, seen, self.settings.hidden);
        let mut writing = RowsWriting::begin(rows, end);
        writing.note(&self.decoding.prompt(&TokensFed::of(&prompt))?.ids);
        let mut written = 1;
        while written < self.settings.most_tokens && !writing.done() {
            let step = writing.step(self.settings.hidden);
            writing.note(&self.decoding.step(&TokensFed::of(&step))?.ids);
            written = written.saturating_add(1);
        }
        Ok(writing.words())
    }
}
