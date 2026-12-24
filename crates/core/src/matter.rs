use std::fmt;

const MOST_ANCHOR_NODES: usize = 4096;
const MOST_ALIAS_BYTES: usize = 256 << 10;
pub(crate) const MOST_MATTER_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    Syntax(String),
    Anchors,
    Anchored,
    Deep,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(cause) => write!(shown, "its front matter is not YAML: {cause}"),
            Self::Anchors => shown.write_str("its front matter expands anchors beyond the limit"),
            Self::Anchored => {
                write!(shown, "its front matter holds more than {MOST_ANCHOR_NODES} values under anchors")
            }
            Self::Deep => write!(shown, "its front matter is nested more than {MOST_MATTER_DEPTH} levels deep"),
        }
    }
}

impl std::error::Error for Unreadable {}

#[derive(Default)]
pub(crate) struct MatterBudget {
    recorded: usize,
    expanded: usize,
    copied: usize,
}

impl MatterBudget {
    pub(crate) fn record(&mut self) -> Result<(), Unreadable> {
        self.recorded = within(self.recorded, 1, MOST_ANCHOR_NODES).ok_or(Unreadable::Anchored)?;
        Ok(())
    }

    pub(crate) fn spend(&mut self, nodes: usize) -> Result<(), Unreadable> {
        self.expanded = within(self.expanded, nodes, MOST_ANCHOR_NODES).ok_or(Unreadable::Anchors)?;
        Ok(())
    }

    pub(crate) fn copy(&mut self, bytes: usize) -> Result<(), Unreadable> {
        self.copied = within(self.copied, bytes, MOST_ALIAS_BYTES).ok_or(Unreadable::Anchors)?;
        Ok(())
    }
}

fn within(used: usize, more: usize, most: usize) -> Option<usize> {
    used.checked_add(more).filter(|sum| *sum <= most)
}
