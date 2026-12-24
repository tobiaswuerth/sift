use crate::numbers::{NumberForm, NumberStyle, whole};
use crate::office::xml::{Namespace, Tag};

pub(super) const SLIDE_LEVELS: usize = 9;
const FIRST_NUMBER: u32 = 1;
const LONGEST_SCHEME: usize = 32;

struct CountedForm {
    begins: &'static str,
    style: NumberStyle,
}

const COUNTED_FORMS: [CountedForm; 4] = [
    CountedForm { begins: "alphaLc", style: NumberStyle::small(NumberForm::CountedLetters) },
    CountedForm { begins: "alphaUc", style: NumberStyle::capital(NumberForm::CountedLetters) },
    CountedForm { begins: "romanLc", style: NumberStyle::small(NumberForm::Roman) },
    CountedForm { begins: "romanUc", style: NumberStyle::capital(NumberForm::Roman) },
];

#[derive(Clone, PartialEq, Eq)]
pub(super) struct SlideScheme {
    kind: String,
    start: u32,
}

struct SlideCount {
    scheme: SlideScheme,
    next: u32,
}

#[derive(Default)]
pub(super) struct SlideNumbers {
    levels: [Option<SlideCount>; SLIDE_LEVELS],
}

impl SlideScheme {
    pub(super) fn of(bullet: &Tag) -> Self {
        let named = |name: &str| bullet.attribute(Namespace::Unbound, name).unwrap_or_default();
        let kind = Some(named("type")).filter(|kind| kind.len() <= LONGEST_SCHEME).unwrap_or_default();
        Self { kind: kind.to_owned(), start: whole(named("startAt")).unwrap_or(FIRST_NUMBER) }
    }

    fn written(&self, number: u32) -> String {
        let form = COUNTED_FORMS.iter().find(|form| self.kind.starts_with(form.begins));
        let figure = form.map_or(NumberStyle::FIGURES, |form| form.style).written(number);
        if self.kind.ends_with("ParenBoth") {
            format!("({figure})")
        } else if self.kind.ends_with("ParenR") {
            format!("{figure})")
        } else if self.kind.ends_with("Period") {
            format!("{figure}.")
        } else {
            figure
        }
    }
}

impl SlideNumbers {
    pub(super) fn count(&mut self, level: usize, scheme: Option<SlideScheme>) -> Option<String> {
        let mut levels = self.levels.iter_mut().skip(level.min(SLIDE_LEVELS.saturating_sub(1)));
        let own = levels.next()?;
        levels.for_each(|deeper| *deeper = None);
        let before = own.take();
        let scheme = scheme?;
        let number = before.filter(|count| count.scheme == scheme).map_or(scheme.start, |count| count.next);
        let label = scheme.written(number);
        *own = Some(SlideCount { scheme, next: number.saturating_add(1) });
        Some(label)
    }
}
