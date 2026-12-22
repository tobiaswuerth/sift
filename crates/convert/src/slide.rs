pub(crate) const NOTES_PREFIX: &str = "Notes: ";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Voice {
    Slide,
    Notes,
}
