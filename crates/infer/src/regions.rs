use sift_model::tokens::Tokens;

use crate::fitting::{PixelBounds, fitted, resampled};
use crate::patches::{PatchBatch, PatchGrid, Patched, Raster};
use crate::prompting::{MOST_ROWS_WRITING, PromptBatch, PromptRow, ReaderPrompt, ReadingAsk, RowsWriting, end_token};
use crate::session::decoding::{Decoding, ReaderFiles, TokensFed, Viewing};
use crate::session::{Breakdown, Runtime};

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
        let viewing = Viewing::open(runtime, files.sight)?;
        let decoding = Decoding::open(runtime, files, settings.layers, settings.room)?;
        Ok(Self { viewing, decoding, tokens, settings })
    }

    pub fn read(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<String>, Breakdown> {
        let mut texts = Vec::with_capacity(regions.len());
        for batch in regions.chunks(MOST_ROWS_WRITING) {
            texts.extend(self.read_batch(batch)?);
        }
        Ok(texts)
    }

    fn read_batch(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<String>, Breakdown> {
        let cut = regions.iter().map(|region| self.cut(&region.raster)).collect::<Result<Vec<Patched>, Breakdown>>()?;
        let seen = self.viewing.look(&PatchBatch::of(&cut, self.settings.grid))?;
        let merge = self.settings.grid.merge.max(1);
        let row = |region: &RegionAsked<'_>, patches: &Patched| {
            let prompt = ReaderPrompt::of(&self.tokens, region.ask).map_err(Breakdown::Unrecorded)?;
            Ok(prompt.row([patches.rows.div_euclid(merge), patches.columns.div_euclid(merge)]))
        };
        let rows: Vec<PromptRow> =
            regions.iter().zip(&cut).map(|(region, patches)| row(region, patches)).collect::<Result<_, Breakdown>>()?;
        let words = self.written(&rows, &seen)?;
        words.iter().map(|ids| self.tokens.text(ids).map_err(Breakdown::Unrecorded)).collect()
    }

    fn cut(&self, raster: &Raster<'_>) -> Result<Patched, Breakdown> {
        let grid = self.settings.grid;
        let unfit = || Breakdown::Picture { width: raster.width, height: raster.height };
        let block = grid.patch.saturating_mul(grid.merge);
        let [height, width] = fitted(raster.height, raster.width, block, self.settings.bounds).ok_or_else(unfit)?;
        let pixels = resampled(raster, height, width);
        Patched::cut(&Raster { height, width, pixels: &pixels }, grid).ok_or_else(unfit)
    }

    fn written(&mut self, rows: &[PromptRow], seen: &[Vec<f32>]) -> Result<Vec<Vec<u32>>, Breakdown> {
        let end = end_token(&self.tokens).map_err(Breakdown::Unrecorded)?;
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
