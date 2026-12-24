#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Round {
    Midway,
    Final,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub(crate) added: u64,
    pub(crate) changed: u64,
    pub(crate) removed: u64,
    pub(crate) unchanged: u64,
    pub(crate) passages: u64,
}

impl Changes {
    pub(crate) const fn plus(self, other: Self) -> Self {
        Self {
            added: self.added.saturating_add(other.added),
            changed: self.changed.saturating_add(other.changed),
            removed: self.removed.saturating_add(other.removed),
            unchanged: self.unchanged.saturating_add(other.unchanged),
            passages: self.passages.saturating_add(other.passages),
        }
    }
}
