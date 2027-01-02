use crate::rounding::Shapes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldSizes {
    pub length: usize,
    pub padding: usize,
    pub dropped: usize,
}

impl FoldSizes {
    #[must_use]
    pub const fn of(joined: usize, needed: usize, shapes: Shapes) -> Self {
        let length = shapes.tokens(needed.saturating_add(1));
        let padding = length.saturating_sub(joined).saturating_add(1);
        Self { length, padding, dropped: joined.saturating_sub(length).saturating_add(1) }
    }
}
