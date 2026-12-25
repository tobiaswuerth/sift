use std::path::Path;

use sift_model::package::Device;
use sift_model::reading_package::{ReadingPackage, ReadingReference};
use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;
use sift_sched::pool::{Alongside, alongside, cores};

pub use crate::asking::REFERENCE_WORDS;
use crate::asking::{PictureSizing, SeatPrompts};
use crate::fitting::{PixelBounds, resampled};
use crate::patches::{PatchBatch, PatchGrid, Patched, Raster};
use crate::prompting::{MOST_ROWS_WRITING, PromptBatch, PromptRow, ReadingAsk, RowWritten, RowsWriting};
use crate::reader_engines::{EnginePart, ReaderBoxes};
use crate::reader_files::processor_files;
use crate::session::decoding::{Decoding, DecodingSizes, ReaderFiles, ReaderRoute, TokensFed, Viewing, WordsChosen};
use crate::session::reseating::{SeatsFilled, begin, fold, reseat};
use crate::session::rungs::{context_of, engine_rung};
use crate::session::seating::SeatFault;
use crate::session::{Breakdown, Runtime};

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

    #[must_use]
    pub fn on_engines(boxes: &ReaderBoxes) -> Self {
        Self {
            rows: wide(boxes.rows),
            sight_rows: wide(boxes.pictures),
            prompt_rows: wide(boxes.prompt_rows),
            room: wide(boxes.room),
            hands: cores(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderSettings {
    pub grid: PatchGrid,
    pub sizing: PictureSizing,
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
    asking: SeatPrompts,
}

fn wide(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn settings_of(package: &ReadingPackage, batching: ReaderBatching) -> ReaderSettings {
    let recipe = package.recipe();
    ReaderSettings {
        grid: PatchGrid { patch: wide(recipe.patch), merge: wide(recipe.merge), side: wide(recipe.side) },
        sizing: PictureSizing::Within(PixelBounds { least: wide(recipe.least_pixels), most: wide(recipe.most_pixels) }),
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

fn cut(raster: &Raster<'_>, grid: PatchGrid, sizing: PictureSizing) -> Result<Patched, Breakdown> {
    let unfit = || Breakdown::Picture { width: raster.width, height: raster.height };
    let block = grid.patch.saturating_mul(grid.merge);
    let [height, width] = sizing.sides(raster.height, raster.width, block).ok_or_else(unfit)?;
    let pixels = resampled(raster, height, width);
    Patched::cut(&Raster { height, width, pixels: &pixels }, grid).ok_or_else(unfit)
}

fn prepared(regions: &[RegionAsked<'_>], settings: &ReaderSettings) -> Result<Vec<Patched>, Breakdown> {
    let (grid, sizing) = (settings.grid, settings.sizing);
    let all = |group: &[RegionAsked<'_>]| -> Result<Vec<Patched>, Breakdown> {
        group.iter().map(|region| cut(&region.raster, grid, sizing)).collect()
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

pub struct SeatedParts {
    pub tokens: Tokens,
    pub settings: ReaderSettings,
    pub prompts: SeatPrompts,
}

pub fn seated(runtime: &Runtime, files: &ReaderFiles<'_>, parts: SeatedParts) -> Result<RegionReader, Breakdown> {
    let SeatedParts { tokens, settings, prompts } = parts;
    let viewing = Viewing::open(runtime, files.sight, files.route)?;
    let batching = settings.batching;
    let sizes = DecodingSizes { layers: settings.layers, room: batching.room, prompt_rows: batching.prompt_rows };
    let decoding = Decoding::open(runtime, files, sizes)?;
    Ok(RegionReader { viewing, decoding, tokens, settings, asking: prompts })
}

pub struct RungOpening<'a> {
    pub runtime: &'a Runtime,
    pub rung: &'a Path,
    pub blank: &'a Path,
}

impl RungOpening<'_> {
    pub fn boxes(&self, sized: impl Fn(u32) -> ReaderBoxes) -> Result<ReaderBoxes, Breakdown> {
        let held = engine_rung(self.runtime, self.rung)?;
        let boxes = sized(held.rows);
        if held.tokens < boxes.prompt {
            let what =
                format!("says prompts of {} tokens, where one of this model has up to {}", held.tokens, boxes.prompt);
            return Err(Breakdown::Unrecorded(Unfit::Record(what)));
        }
        Ok(boxes)
    }

    pub fn opened(&self, parts: SeatedParts) -> Result<RegionReader, Breakdown> {
        let part = |part: EnginePart| context_of(self.rung, part.folder());
        let (decoder, prompter, sight) = (part(EnginePart::Step), part(EnginePart::Prompt), part(EnginePart::Sight));
        let (fold, stack, seat) = (part(EnginePart::Fold), part(EnginePart::Stack), part(EnginePart::Seat));
        let files = ReaderFiles {
            decoder: &decoder,
            prompter: Some(&prompter),
            fold: &fold,
            seat: &seat,
            stack: &stack,
            blank: self.blank,
            sight: &sight,
            route: ReaderRoute::Engine,
        };
        seated(self.runtime, &files, parts)
    }
}

impl RegionReader {
    pub fn open(
        runtime: &Runtime,
        files: &ReaderFiles<'_>,
        tokens: Tokens,
        settings: ReaderSettings,
    ) -> Result<Self, Breakdown> {
        seated(runtime, files, SeatedParts { tokens, settings, prompts: SeatPrompts::Reader })
    }

    pub fn of(
        runtime: &Runtime,
        package: &ReadingPackage,
        device: Device,
        batching: ReaderBatching,
    ) -> Result<Self, Breakdown> {
        let tokens = Tokens::load(package.tokenizer(), package.recipe().most_words).map_err(Breakdown::Unrecorded)?;
        Self::open(runtime, &processor_files(&package.files(device)), tokens, settings_of(package, batching))
    }

    pub fn on_engines(runtime: &Runtime, package: &ReadingPackage, rung: &Path) -> Result<Self, Breakdown> {
        let blank = package.files(Device::Gpu).blank;
        let opening = RungOpening { runtime, rung, blank: &blank };
        let boxes = opening.boxes(|rows| ReaderBoxes::of(package.recipe(), rows))?;
        let tokens = Tokens::load(package.tokenizer(), package.recipe().most_words).map_err(Breakdown::Unrecorded)?;
        let settings = settings_of(package, ReaderBatching::on_engines(&boxes));
        opening.opened(SeatedParts { tokens, settings, prompts: SeatPrompts::Reader })
    }

    #[must_use]
    pub fn bounded(mut self, most_words: usize) -> Self {
        self.settings.most_tokens = self.settings.most_tokens.min(most_words);
        self
    }

    pub fn reread(&mut self, reference: &ReadingReference) -> Result<ReadingReference, Breakdown> {
        let (pixels, kept) = (self.asking.shown(reference), self.asking.reference_words());
        let raster = Raster { height: wide(reference.height), width: wide(reference.width), pixels: &pixels };
        let asked = [RegionAsked { raster, ask: ReadingAsk::Text }];
        let most = self.settings.most_tokens;
        self.settings.most_tokens = self.settings.batching.room.saturating_add(kept).saturating_add(1);
        let read = ReadingSeats::begin(self, 2, &[]).and_then(|mut seats| {
            let mut read = seats.turn(self, &asked)?;
            read.extend(seats.turn(self, &asked)?);
            while !seats.idle() {
                read.extend(seats.turn(self, &[])?);
            }
            Ok(read)
        });
        self.settings.most_tokens = most;
        let mut readings = read?.into_iter().map(|done| ReadingReference {
            height: reference.height,
            width: reference.width,
            words: done.words,
            sure: done.sure.into_iter().map(f64::from).collect(),
        });
        let (mut alone, beside) = (readings.next().unwrap_or_default(), readings.next().unwrap_or_default());
        let ends = self.asking.ends(&self.tokens).map_err(Breakdown::Unrecorded)?;
        if let Some(word) = alone.until(&ends).unlike(&beside.until(&ends)) {
            return Err(Breakdown::Misread { word });
        }
        alone.words.truncate(kept);
        alone.sure.truncate(kept);
        Ok(alone)
    }

    pub fn checked(mut self, reference: &ReadingReference) -> Result<Self, Breakdown> {
        let read = self.reread(reference)?;
        reference.unlike(&read).map_or(Ok(self), |word| Err(Breakdown::Misread { word }))
    }

    pub fn read(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<String>, Breakdown> {
        let words = self.words(regions)?;
        words.iter().map(|ids| self.worded(ids)).collect()
    }

    #[must_use]
    pub fn takes(&self, height: usize, width: usize) -> bool {
        let block = self.settings.grid.patch.saturating_mul(self.settings.grid.merge);
        self.settings.sizing.sides(height, width, block).is_some()
    }

    pub fn worded(&self, words: &[u32]) -> Result<String, Breakdown> {
        self.tokens.text(words).map_err(Breakdown::Unrecorded)
    }

    pub fn words(&mut self, regions: &[RegionAsked<'_>]) -> Result<Vec<Vec<u32>>, Breakdown> {
        let rows = self.settings.batching.rows.min(regions.len());
        let mut seats = ReadingSeats::of(self, rows)?;
        let mut read: Vec<RegionRead> = Vec::with_capacity(regions.len());
        let mut waiting = regions;
        while !waiting.is_empty() || !seats.idle() {
            let (now, later) = waiting.split_at(seats.free().min(waiting.len()));
            read.extend(seats.turn(self, now)?);
            waiting = later;
        }
        read.sort_by_key(|done| done.ticket);
        Ok(read.into_iter().map(|done| done.words).collect())
    }
}

fn prompts_of(reader: &mut RegionReader, regions: &[RegionAsked<'_>]) -> Result<PromptsMade, Breakdown> {
    let settings = reader.settings;
    let cut = prepared(regions, &settings)?;
    let mut seen = Vec::with_capacity(cut.len());
    for part in cut.chunks(settings.batching.sight_rows.max(1)) {
        seen.extend(reader.viewing.look(&PatchBatch::of(part, settings.grid))?);
    }
    let merge = settings.grid.merge.max(1);
    let (asking, tokens) = (&reader.asking, &reader.tokens);
    let blocks = |patches: &Patched| [patches.rows.div_euclid(merge), patches.columns.div_euclid(merge)];
    let row = |(region, patches): (&RegionAsked<'_>, &Patched)| asking.row(tokens, region.ask, blocks(patches));
    let rows: Vec<PromptRow> =
        regions.iter().zip(&cut).map(row).collect::<Result<_, Unfit>>().map_err(Breakdown::Unrecorded)?;
    let laid = |(features, patches): (Vec<f32>, &Patched)| asking.laid(features, blocks(patches)[1], settings.hidden);
    let seen: Vec<Vec<f32>> = seen.into_iter().zip(&cut).map(laid).collect();
    let batch = PromptBatch::of(&rows, &seen, settings.hidden);
    Ok(PromptsMade { rows, batch })
}

struct PromptsMade {
    rows: Vec<PromptRow>,
    batch: PromptBatch,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegionRead {
    pub ticket: usize,
    pub words: Vec<u32>,
    pub sure: Vec<f32>,
    pub whole: bool,
}

pub struct ReadingSeats {
    writing: RowsWriting,
    tickets: Vec<Option<usize>>,
    sure: Vec<Vec<f32>>,
    fed: usize,
}

impl ReadingSeats {
    pub fn begin(reader: &mut RegionReader, count: usize, ends: &[i64]) -> Result<Self, Breakdown> {
        let count = count.clamp(1, MOST_ROWS_WRITING);
        begin(&mut reader.decoding, count)?;
        let writing = RowsWriting::seats(count, ends, reader.settings.most_tokens);
        Ok(Self { writing, tickets: vec![None; count], sure: vec![Vec::new(); count], fed: 0 })
    }

    pub fn of(reader: &mut RegionReader, count: usize) -> Result<Self, Breakdown> {
        let ends = reader.asking.ends(&reader.tokens).map_err(Breakdown::Unrecorded)?;
        Self::begin(reader, count, &ends)
    }

    #[must_use]
    pub fn free(&self) -> usize {
        self.tickets.iter().filter(|ticket| ticket.is_none()).count()
    }

    #[must_use]
    pub const fn fed(&self) -> usize {
        self.fed
    }

    #[must_use]
    pub fn idle(&self) -> bool {
        self.tickets.iter().all(Option::is_none)
    }

    fn hear(&mut self, rows: &[usize], chosen: &WordsChosen) {
        let rested = self.writing.rested();
        for (row, share) in rows.iter().zip(&chosen.sure).filter(|(row, _)| !rested.contains(row)) {
            let Some(held) = self.sure.get_mut(*row) else { continue };
            held.push(*share);
        }
        self.writing.note_at(rows, &chosen.ids);
    }

    fn seat(&mut self, reader: &mut RegionReader, fresh: &[RegionAsked<'_>]) -> Result<(), Breakdown> {
        let open: Vec<usize> =
            self.tickets.iter().enumerate().filter(|(_, held)| held.is_none()).map(|(row, _)| row).collect();
        if fresh.len() > open.len() {
            return Err(Breakdown::Seating(SeatFault::Full { came: fresh.len(), free: open.len() }));
        }
        let (taken, idle) = open.split_at(fresh.len());
        if fresh.is_empty() {
            return fold(&mut reader.decoding, idle);
        }
        let made = prompts_of(reader, fresh)?;
        let filled = SeatsFilled { seats: taken, idle, fed: &TokensFed::of(&made.batch) };
        let first = reseat(&mut reader.decoding, &filled)?;
        for (row, prompt) in taken.iter().zip(&made.rows) {
            self.writing.seat(*row, prompt);
            let (Some(ticket), Some(sure)) = (self.tickets.get_mut(*row), self.sure.get_mut(*row)) else { continue };
            *ticket = Some(self.fed);
            sure.clear();
            self.fed = self.fed.saturating_add(1);
        }
        self.hear(taken, &first);
        Ok(())
    }

    pub fn turn(&mut self, reader: &mut RegionReader, fresh: &[RegionAsked<'_>]) -> Result<Vec<RegionRead>, Breakdown> {
        self.seat(reader, fresh)?;
        let all: Vec<usize> = (0..self.tickets.len()).collect();
        let mut steps = 0;
        while steps < reader.settings.batching.room.max(1) && !self.writing.done() {
            let step = self.writing.step(reader.settings.hidden);
            let chosen = reader.decoding.step(&TokensFed::of(&step))?;
            self.hear(&all, &chosen);
            steps = steps.saturating_add(1);
        }
        let mut read = Vec::new();
        for row in self.writing.rested() {
            let Some(ticket) = self.tickets.get_mut(row).and_then(Option::take) else { continue };
            let sure = self.sure.get_mut(row).map_or_else(Vec::new, std::mem::take);
            let RowWritten { words, whole } = self.writing.taken(row);
            read.push(RegionRead { ticket, words, sure, whole });
        }
        Ok(read)
    }
}
