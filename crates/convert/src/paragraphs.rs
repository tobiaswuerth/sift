use std::iter;

const FARTHEST_LETTER: usize = 64;
const WIDER_GAP: f32 = 1.3;
const SMALLEST_STEP: f32 = 1.0;
const SMALLEST_INDENT: f32 = 0.5;
const LARGEST_INDENT: f32 = 3.0;
const SAME_EDGE: f32 = 0.25;
const WORD_HYPHENS: &[char] = &['-', '\u{ad}', '\u{2010}'];
const GOING_ON: &[char] = &[',', '-', '\u{ad}', '\u{2010}', '\u{2013}', '\u{2014}', '\u{3001}', '\u{ff0c}'];

#[derive(Clone, Copy)]
pub(crate) struct LinePlace {
    pub(crate) left: f32,
    pub(crate) baseline: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct PrintedLine {
    pub(crate) place: LinePlace,
    pub(crate) right: f32,
}

pub(crate) struct PrintedLetter {
    pub(crate) sign: char,
    pub(crate) place: LinePlace,
}

struct PageSetting<'a> {
    lines: &'a [Option<PrintedLine>],
    usual: f32,
    wider: Vec<bool>,
}

pub(crate) fn parted(text: &str, lines: &[Option<PrintedLine>]) -> String {
    let steps = steps(lines);
    let Some(usual) = usual_step(&steps) else { return text.to_owned() };
    let setting = PageSetting { lines, usual, wider: wider_gaps(&steps, usual) };
    let mut parted = String::with_capacity(text.len());
    let mut above = "";
    for (at, line) in text.lines().enumerate() {
        if (setting.gap_above(at) && !above.ends_with(WORD_HYPHENS)) || (closed(above) && setting.indented(at)) {
            parted.push('\n');
        }
        parted.push_str(line);
        parted.push('\n');
        above = line;
    }
    parted
}

fn steps(lines: &[Option<PrintedLine>]) -> Vec<Option<f32>> {
    let above = iter::once(&None).chain(lines);
    let steps = above.zip(lines).map(|(above, line)| Some(step((*above)?.place, (*line)?.place)));
    steps.map(|step| step.filter(|step| *step > SMALLEST_STEP)).collect()
}

fn usual_step(steps: &[Option<f32>]) -> Option<f32> {
    let mut steps: Vec<f32> = steps.iter().copied().flatten().collect();
    steps.sort_unstable_by(f32::total_cmp);
    steps.get(steps.len().saturating_sub(1) / 2).copied()
}

fn wider_gaps(steps: &[Option<f32>], usual: f32) -> Vec<bool> {
    let ahead = passed(steps.iter());
    let behind = passed(steps.iter().rev());
    let beside = ahead.iter().zip(behind.iter().rev()).map(|(ahead, behind)| match (ahead, behind) {
        (Some(ahead), Some(behind)) => Some(ahead.min(*behind)),
        (lone, other) => lone.or(*other),
    });
    let wider = |gap: f32, nearest: f32| gap > usual * WIDER_GAP && gap > nearest * WIDER_GAP;
    let pairs = steps.iter().zip(beside).map(|(gap, nearest)| gap.zip(nearest));
    pairs.map(|pair| pair.is_some_and(|(gap, nearest)| wider(gap, nearest))).collect()
}

fn passed<'a>(steps: impl Iterator<Item = &'a Option<f32>>) -> Vec<Option<f32>> {
    let mut last = None;
    let mut passed = Vec::new();
    for step in steps {
        passed.push(last);
        last = step.or(last);
    }
    passed
}

fn step(above: LinePlace, line: LinePlace) -> f32 {
    above.baseline - line.baseline
}

fn closed(line: &str) -> bool {
    line.trim_end().chars().next_back().is_some_and(|last| !last.is_alphanumeric() && !GOING_ON.contains(&last))
}

impl PageSetting<'_> {
    fn place(&self, at: usize) -> Option<LinePlace> {
        self.lines.get(at).copied().flatten().map(|line| line.place)
    }

    fn above(&self, at: usize) -> Option<LinePlace> {
        at.checked_sub(1).and_then(|above| self.place(above))
    }

    fn gap_above(&self, at: usize) -> bool {
        self.wider.get(at).copied().unwrap_or(false)
    }

    fn indented(&self, at: usize) -> bool {
        let next = self.place(at.saturating_add(1));
        let Some(((above, line), next)) = self.above(at).zip(self.place(at)).zip(next) else { return false };
        let indent = (line.left - above.left) / self.usual;
        let returned = (next.left - above.left).abs() <= self.usual * SAME_EDGE;
        let below = step(above, line) > SMALLEST_STEP && step(line, next) > SMALLEST_STEP;
        below && returned && (SMALLEST_INDENT..=LARGEST_INDENT).contains(&indent)
    }
}

pub(crate) struct LetterTrail<'a> {
    rest: &'a [PrintedLetter],
}

impl<'a> LetterTrail<'a> {
    pub(crate) const fn of(letters: &'a [PrintedLetter]) -> Self {
        Self { rest: letters }
    }

    pub(crate) fn find(&mut self, sign: char) -> Option<LinePlace> {
        let at = self.rest.iter().take(FARTHEST_LETTER).position(|letter| letter.sign == sign)?;
        let (_, from) = self.rest.split_at_checked(at)?;
        let (found, after) = from.split_first()?;
        self.rest = after;
        Some(found.place)
    }
}

pub(crate) fn printed_lines(text: &str, letters: &[PrintedLetter]) -> Vec<Option<PrintedLine>> {
    let mut trail = LetterTrail::of(letters);
    text.lines()
        .map(|line| {
            let mut found = line.chars().filter(|sign| !sign.is_whitespace()).map(|sign| trail.find(sign));
            let first = found.next().flatten();
            let right = found.flatten().map(|letter| letter.left).reduce(f32::max);
            first.map(|begun| PrintedLine { place: begun, right: right.unwrap_or(begun.left) })
        })
        .collect()
}
