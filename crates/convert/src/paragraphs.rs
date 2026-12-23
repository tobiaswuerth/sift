const WIDER_GAP: f32 = 1.3;
const SMALLEST_STEP: f32 = 1.0;
const SMALLEST_INDENT: f32 = 0.5;
const LARGEST_INDENT: f32 = 3.0;
const SAME_EDGE: f32 = 0.25;
const GOING_ON: &[char] = &[',', '-', '\u{ad}', '\u{2010}', '\u{2013}', '\u{2014}', '\u{3001}', '\u{ff0c}'];

#[derive(Clone, Copy)]
pub(crate) struct LinePlace {
    pub(crate) left: f32,
    pub(crate) baseline: f32,
}

struct PageSetting<'a> {
    places: &'a [Option<LinePlace>],
    usual: f32,
}

pub(crate) fn parted(text: &str, places: &[Option<LinePlace>]) -> String {
    let Some(usual) = usual_step(places) else { return text.to_owned() };
    let setting = PageSetting { places, usual };
    let mut parted = String::with_capacity(text.len());
    let mut above = "";
    for (at, line) in text.lines().enumerate() {
        if setting.gap_above(at) || (closed(above) && setting.indented(at)) {
            parted.push('\n');
        }
        parted.push_str(line);
        parted.push('\n');
        above = line;
    }
    parted
}

fn usual_step(places: &[Option<LinePlace>]) -> Option<f32> {
    let lines = places.iter().zip(places.iter().skip(1));
    let steps = lines.filter_map(|(above, line)| Some(step((*above)?, (*line)?)));
    let mut steps: Vec<f32> = steps.filter(|step| *step > SMALLEST_STEP).collect();
    steps.sort_unstable_by(f32::total_cmp);
    steps.get(steps.len().saturating_sub(1) / 2).copied()
}

fn step(above: LinePlace, line: LinePlace) -> f32 {
    above.baseline - line.baseline
}

fn closed(line: &str) -> bool {
    line.trim_end().chars().next_back().is_some_and(|last| !last.is_alphanumeric() && !GOING_ON.contains(&last))
}

impl PageSetting<'_> {
    fn place(&self, at: usize) -> Option<LinePlace> {
        self.places.get(at).copied().flatten()
    }

    fn above(&self, at: usize) -> Option<LinePlace> {
        at.checked_sub(1).and_then(|above| self.place(above))
    }

    fn gap_above(&self, at: usize) -> bool {
        let gap = self.above(at).zip(self.place(at)).map(|(above, line)| step(above, line));
        gap.is_some_and(|gap| gap > self.usual * WIDER_GAP)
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
