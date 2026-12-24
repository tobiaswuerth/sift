use std::io::{self, Write};

use sift_core::num::{far, wide};
use sift_model::gpu::gigabytes;

use crate::progress::{Arrived, Headway, Onlooker};
use crate::screen::{Paint, Screen};

const MEGABYTE: u64 = 1_000_000;
const GIGABYTE: u64 = 1_000 * MEGABYTE;
const HUNDRED: u64 = 100;
const TOLD_TENTH: u64 = 10;
const BAR: usize = 14;
const SECONDS_A_MINUTE: u64 = 60;
const COUNTED_IN_SECONDS: u64 = 2 * SECONDS_A_MINUTE;
const IN_ALL: &str = "in all";

#[derive(Clone)]
struct BoardRow {
    load: String,
    held: u64,
    length: u64,
    rate: u64,
    headway: Headway,
}

#[derive(Default)]
struct BoardPace {
    rate: String,
    left: String,
}

pub struct Board<W: Write> {
    to: W,
    screen: Screen,
    rows: Vec<BoardRow>,
    drawn: usize,
}

#[must_use]
pub fn sized(bytes: u64) -> String {
    if bytes >= GIGABYTE {
        return gigabytes(bytes);
    }
    let tenths = (bytes % MEGABYTE).saturating_mul(TOLD_TENTH) / MEGABYTE;
    format!("{}.{tenths} MB", bytes / MEGABYTE)
}

fn left(seconds: u64) -> String {
    if seconds < COUNTED_IN_SECONDS {
        return format!("{seconds} s left");
    }
    format!("{} min left", seconds.div_ceil(SECONDS_A_MINUTE))
}

impl BoardRow {
    fn percent(&self) -> u64 {
        self.held.saturating_mul(HUNDRED).checked_div(self.length).unwrap_or(HUNDRED)
    }

    fn pace(&self) -> Option<BoardPace> {
        let seconds = self.length.saturating_sub(self.held).checked_div(self.rate)?;
        Some(BoardPace { rate: format!("{}/s", sized(self.rate)), left: left(seconds) })
    }

    fn line(&self) -> String {
        let (load, percent, length) = (&self.load, self.percent(), sized(self.length));
        match self.headway {
            Headway::Arriving => {
                let pace = self.pace().map_or_default(|BoardPace { rate, left }| format!(", {rate}, {left}"));
                format!("{load}: {percent} % of {length}{pace}")
            }
            Headway::Whole => format!("{load}: all {length} are here"),
            Headway::Stopped => format!("{load}: stopped at {percent} % of {length}"),
        }
    }

    fn bar(&self, screen: Screen) -> String {
        let percent = self.percent();
        let filled = far(percent.saturating_mul(wide(BAR)) / HUNDRED);
        let ended = |left: &str| BoardPace { rate: sized(self.length), left: left.to_owned() };
        let (paint, pace) = match self.headway {
            Headway::Arriving => (Paint::Lively, self.pace().unwrap_or_default()),
            Headway::Whole => (Paint::Good, ended("here")),
            Headway::Stopped => (Paint::Bad, ended("stopped")),
        };
        let bar = screen.painted(paint, &"#".repeat(filled));
        let rest = ".".repeat(BAR.saturating_sub(filled));
        format!("  {:<26} [{bar}{rest}] {percent:>3} %  {:>10}  {}", self.load, pace.rate, pace.left)
    }

    fn joined(rows: &[Self]) -> Option<Self> {
        let going: Vec<&Self> = rows.iter().filter(|row| row.headway != Headway::Stopped).collect();
        let summed = |of: fn(&Self) -> u64| going.iter().map(|row| of(row)).fold(0, u64::saturating_add);
        (going.len() > 1).then(|| Self {
            load: IN_ALL.to_owned(),
            held: summed(|row| row.held),
            length: summed(|row| row.length),
            rate: summed(|row| if row.headway == Headway::Arriving { row.rate } else { 0 }),
            headway: if going.iter().any(|row| row.headway == Headway::Arriving) {
                Headway::Arriving
            } else {
                Headway::Whole
            },
        })
    }
}

impl<W: Write> Board<W> {
    pub const fn new(to: W, screen: Screen) -> Self {
        Self { to, screen, rows: Vec::new(), drawn: 0 }
    }

    fn note(&mut self, now: BoardRow) -> bool {
        let Some(row) = self.rows.iter_mut().find(|row| row.load == now.load) else {
            self.rows.push(now);
            return true;
        };
        let further = row.percent() / TOLD_TENTH != now.percent() / TOLD_TENTH || row.headway != now.headway;
        *row = now;
        further
    }

    fn draw(&mut self) -> io::Result<()> {
        let above = if self.drawn > 0 { format!("\u{1b}[{}A\u{1b}[J", self.drawn) } else { String::new() };
        let total = BoardRow::joined(&self.rows);
        let bars: Vec<String> = self.rows.iter().chain(&total).map(|row| row.bar(self.screen)).collect();
        self.drawn = bars.len();
        self.say(&format!("{above}{}", bars.join("\n")))
    }

    fn say(&mut self, line: &str) -> io::Result<()> {
        writeln!(self.to, "{line}")?;
        self.to.flush()
    }
}

impl<W: Write + Send> Onlooker for Board<W> {
    fn tell(&mut self, step: &Arrived<'_>) {
        let Arrived { load, held, length, rate, headway } = *step;
        let now = BoardRow { load: load.to_owned(), held, length, rate, headway };
        let line = now.line();
        let further = self.note(now);
        let shown = match (self.screen.drawn(), further) {
            (true, _) => self.draw(),
            (false, true) => self.say(&line),
            (false, false) => Ok(()),
        };
        shown.unwrap_or_default();
    }
}
