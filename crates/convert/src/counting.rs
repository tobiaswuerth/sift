use sift_core::num::at;

use crate::numbers::{FIGURE_BASE, NumberStyle};

pub(crate) const LIST_LEVELS: usize = 9;
pub(crate) const MOST_LISTS: usize = 1 << 16;
pub(crate) const MOST_LEVEL_TEXT: usize = 128;
const MOST_WRITTEN_NUMBER: usize = 128;

pub(crate) struct LevelRule {
    pub(crate) start: u32,
    pub(crate) style: Option<NumberStyle>,
    pub(crate) text: String,
    pub(crate) legal: bool,
    pub(crate) restart: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) struct CountedLevel<'r> {
    pub(crate) rule: &'r LevelRule,
    pub(crate) start: u32,
}

pub(crate) type CountedLevels<'r> = [Option<CountedLevel<'r>>; LIST_LEVELS];

#[derive(Clone, Copy, Default)]
pub(crate) struct ListCount {
    numbers: [Option<u32>; LIST_LEVELS],
}

impl ListCount {
    pub(crate) const NONE: Self = Self { numbers: [None; LIST_LEVELS] };

    pub(crate) fn next(&mut self, levels: &CountedLevels<'_>, level: u32, anew: Option<u32>) -> Option<String> {
        levels.get(at(level))?;
        self.count(levels, level, anew);
        self.written(levels, level)
    }

    fn count(&mut self, levels: &CountedLevels<'_>, level: u32, anew: Option<u32>) {
        for (of, (number, counted)) in (0..).zip(self.numbers.iter_mut().zip(levels)) {
            let start = counted.map_or(0, |counted| counted.start);
            if of < level {
                number.get_or_insert(start);
            } else if of == level {
                let next = number.map_or(start, |number| number.saturating_add(1));
                *number = Some(anew.unwrap_or(next));
            } else if counted.and_then(|counted| counted.rule.restart).is_none_or(|behind| level < behind) {
                *number = None;
            }
        }
    }

    fn written(&self, levels: &CountedLevels<'_>, level: u32) -> Option<String> {
        let rule = levels.get(at(level)).copied().flatten()?.rule;
        rule.style?;
        let mut label = String::new();
        let mut letters = rule.text.chars().peekable();
        while let Some(letter) = letters.next() {
            let named = letters.peek().filter(|_| letter == '%').and_then(|figure| figure.to_digit(FIGURE_BASE));
            let Some(of) = named.and_then(|figure| figure.checked_sub(1)) else {
                label.push(letter);
                continue;
            };
            letters.next();
            let counted = levels.get(at(of)).copied().flatten();
            let own = counted.and_then(|counted| counted.rule.style).filter(|_| !rule.legal);
            let number = self.numbers.get(at(of)).copied().flatten().unwrap_or(0);
            label.push_str(&own.unwrap_or(NumberStyle::FIGURES).written(number));
        }
        Some(label.trim().to_owned()).filter(|label| label.len() <= MOST_WRITTEN_NUMBER)
    }
}
