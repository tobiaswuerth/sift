use crate::lines::strips::LineStrip;

const BLANK: i64 = 0;
const FIRST_SIGN: i64 = 2;
const FRAME_WIDTH: usize = 4;
const COMMAND_MARK: char = '\\';

pub struct LineFrames<'a> {
    pub classes: &'a [i64],
    pub sure: &'a [f32],
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineRead {
    pub text: String,
    pub sure: f32,
}

pub struct LineAlphabet {
    signs: Vec<String>,
}

fn commanding(sign: &str) -> bool {
    let name = sign.strip_prefix(COMMAND_MARK).unwrap_or_default();
    !name.is_empty() && name.chars().all(char::is_alphabetic)
}

fn mean(values: &[f32]) -> f32 {
    let count = f32::from(u16::try_from(values.len().max(1)).unwrap_or(u16::MAX));
    values.iter().sum::<f32>() / count
}

#[derive(Default)]
struct SignWriting<'a> {
    text: String,
    last: &'a str,
}

impl<'a> SignWriting<'a> {
    fn write(&mut self, sign: &'a str) {
        if commanding(self.last) && sign.starts_with(char::is_alphabetic) {
            self.text.push(' ');
        }
        self.text.push_str(sign);
        self.last = sign;
    }
}

impl LineAlphabet {
    #[must_use]
    pub const fn new(signs: Vec<String>) -> Self {
        Self { signs }
    }

    fn sign(&self, class: i64) -> &str {
        let place = usize::try_from(class.saturating_sub(FIRST_SIGN)).unwrap_or(usize::MAX);
        self.signs.get(place).map_or("", String::as_str)
    }

    #[must_use]
    pub fn read(&self, width: usize, frames: &LineFrames<'_>) -> LineRead {
        let held = width.div_ceil(FRAME_WIDTH);
        let (mut writing, mut before) = (SignWriting::default(), BLANK);
        for class in frames.classes.iter().take(held).copied() {
            if class != before && class != BLANK {
                writing.write(self.sign(class));
            }
            before = class;
        }
        let sure = mean(frames.sure.get(..held).unwrap_or(frames.sure));
        LineRead { text: writing.text.trim().to_owned(), sure }
    }
}

#[must_use]
pub fn surest(lines: usize, strips: &[LineStrip], reads: Vec<LineRead>) -> Vec<String> {
    let mut best: Vec<Option<LineRead>> = vec![None; lines];
    for (strip, read) in strips.iter().zip(reads) {
        let Some(held) = best.get_mut(strip.line) else { continue };
        if held.as_ref().is_none_or(|other| read.sure > other.sure) {
            *held = Some(read);
        }
    }
    best.into_iter().map(|read| read.map_or_else(String::new, |read| read.text)).collect()
}
