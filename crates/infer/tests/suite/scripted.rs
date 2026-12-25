use std::sync::Arc;
use std::time::Duration;

use sift_core::page::{PageEnd, PageTask};
use sift_infer::reading::{PagePlaces, PageStep};
use sift_infer::session::Breakdown;
use sift_proto::page::Picture;
use sift_testkit::latch::Latch;

pub(crate) const BOUND: u32 = 400;
pub(crate) const LOOPING: u32 = 999;
pub(crate) const UNFILLED: u32 = 777;
pub(crate) const WORDY: u32 = 555;
const NUMBERS_A_PIECE: u32 = 12_000;
const RELEASED_WITHIN: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(crate) struct Pause {
    pub(crate) reached: Latch,
    pub(crate) released: Latch,
}

#[derive(Clone, Copy)]
struct Script {
    length: u32,
    written: u32,
}

#[derive(Default)]
pub(crate) struct Scripted {
    pages: Vec<Option<Script>>,
    filled_between_steps: usize,
    steps: u64,
    pub(crate) most_filled_between_steps: usize,
    pub(crate) freed: Vec<usize>,
    breaks_at: Option<u64>,
    short_at: Option<u64>,
    pauses_at: Option<u64>,
    pause: Arc<Pause>,
}

pub(crate) fn piece(length: u32, step: u32) -> String {
    match length {
        LOOPING => "the same line again\n".to_owned(),
        WORDY => {
            let first = step.saturating_mul(NUMBERS_A_PIECE);
            let numbers: Vec<String> =
                (first..first.saturating_add(NUMBERS_A_PIECE)).map(|number| number.to_string()).collect();
            numbers.join(" ") + " "
        }
        _ => format!("p{length}s{step} "),
    }
}

pub(crate) fn alone(length: u32) -> String {
    (0..length.min(BOUND)).map(|step| piece(length, step)).collect()
}

pub(crate) fn page(length: u32) -> Result<Picture, Box<dyn std::error::Error>> {
    Ok(Picture::new(length, 1, vec![0; usize::try_from(length)?.saturating_mul(3)])?)
}

impl Scripted {
    pub(crate) fn of(places: usize) -> Self {
        Self { pages: vec![None; places], ..Self::default() }
    }

    pub(crate) const fn breaking(mut self, at: u64) -> Self {
        self.breaks_at = Some(at);
        self
    }

    pub(crate) const fn short(mut self, at: u64) -> Self {
        self.short_at = Some(at);
        self
    }

    pub(crate) fn pausing(mut self, at: u64, pause: &Arc<Pause>) -> Self {
        (self.pauses_at, self.pause) = (Some(at), Arc::clone(pause));
        self
    }

    pub(crate) fn held(&self) -> usize {
        self.pages.iter().flatten().count()
    }
}

impl PagePlaces for Scripted {
    fn fill(&mut self, place: usize, _task: PageTask, picture: &Picture) -> Result<(), Breakdown> {
        if picture.width() == UNFILLED {
            return Err(Breakdown::Long { tokens: 777, most: 400 });
        }
        self.filled_between_steps = self.filled_between_steps.saturating_add(1);
        self.most_filled_between_steps = self.most_filled_between_steps.max(self.filled_between_steps);
        if let Some(held) = self.pages.get_mut(place) {
            *held = Some(Script { length: picture.width(), written: 0 });
        }
        Ok(())
    }

    fn step(&mut self, at_work: &[usize]) -> Result<Vec<PageStep>, Breakdown> {
        let now = self.steps;
        (self.steps, self.filled_between_steps) = (now.saturating_add(1), 0);
        if self.pauses_at == Some(now) {
            self.pause.reached.release();
            if self.pause.released.closed_after(RELEASED_WITHIN) {
                return Err(Breakdown::Empty);
            }
        }
        if self.breaks_at == Some(now) {
            return Err(Breakdown::Number);
        }
        let mut written = Vec::new();
        for place in at_work {
            let Some(script) = self.pages.get_mut(*place).and_then(Option::as_mut) else {
                written.push(PageStep::End(PageEnd::Whole));
                continue;
            };
            let ended = script.length != LOOPING && script.written == script.length;
            written.push(if ended {
                PageStep::End(PageEnd::Whole)
            } else {
                PageStep::Piece(piece(script.length, script.written))
            });
            script.written = script.written.saturating_add(1);
        }
        if self.short_at == Some(now) {
            written.pop();
        }
        Ok(written)
    }

    fn free(&mut self, place: usize) {
        if let Some(held) = self.pages.get_mut(place) {
            *held = None;
        }
        self.freed.push(place);
    }
}
