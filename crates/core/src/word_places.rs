#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct WordPlace {
    pub start: u32,
    pub span: u32,
}

impl WordPlace {
    pub(crate) const fn behind(self, words: u32) -> Self {
        Self { start: self.start.saturating_add(words), span: self.span }
    }
}

#[derive(Clone, Default)]
pub(crate) struct PlacedForm {
    pub(crate) form: String,
    pub(crate) place: WordPlace,
}

impl PlacedForm {
    pub(crate) fn begin(&mut self, first: &Self) {
        self.form.clone_from(&first.form);
        self.place = first.place;
    }

    pub(crate) fn join(&mut self, next: &Self) {
        self.form.push_str(&next.form);
        self.place.span = self.place.span.saturating_add(next.place.span);
    }
}

pub(crate) struct PlacedTerm {
    pub(crate) text: String,
    pub(crate) place: Option<WordPlace>,
}

impl PlacedTerm {
    pub(crate) const fn piece(text: String) -> Self {
        Self { text, place: None }
    }
}

impl From<&PlacedForm> for PlacedTerm {
    fn from(placed: &PlacedForm) -> Self {
        Self { text: placed.form.clone(), place: Some(placed.place) }
    }
}
