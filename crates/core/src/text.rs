use crate::num::{at, thin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading(u8),
    Paragraph,
    Code,
    Item,
    Table,
}

impl Kind {
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Paragraph => 0,
            Self::Code => 1,
            Self::Item => 2,
            Self::Table => 3,
            Self::Heading(level) => 10 + level,
        }
    }

    #[must_use]
    pub const fn of(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::Paragraph),
            1 => Some(Self::Code),
            2 => Some(Self::Item),
            3 => Some(Self::Table),
            11..=16 => Some(Self::Heading(tag - 10)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub first_line: u32,
    pub last_line: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Converted {
    text: String,
    starts: Vec<u32>,
    blocks: Vec<Block>,
}

impl Converted {
    #[must_use]
    pub fn laid(text: &str) -> Self {
        let lines = text.trim_start_matches('\u{feff}').split('\n').map(|line| line.trim_end_matches('\r'));
        let text = lines.collect::<Vec<_>>().join("\n");
        let after = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n').map(|(place, _)| place + 1);
        let starts = [0].into_iter().chain(after).filter(|start| *start < text.len()).map(thin).collect();
        Self { text, starts, blocks: Vec::new() }
    }

    #[must_use]
    pub fn blocked(mut self, blocks: Vec<Block>) -> Self {
        self.blocks = blocks;
        self
    }

    #[must_use]
    pub fn lines(&self) -> u32 {
        thin(self.starts.len())
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    #[must_use]
    pub fn start(&self, line: u32) -> usize {
        let start = line.checked_sub(1).and_then(|before| self.starts.get(at(before)));
        start.map_or(self.text.len(), |start| at(*start))
    }

    #[must_use]
    pub fn span(&self, first: u32, last: u32) -> &str {
        let lines = self.text.get(self.start(first)..self.start(last.saturating_add(1))).unwrap_or_default();
        lines.strip_suffix('\n').unwrap_or(lines)
    }

    #[must_use]
    pub fn line_at(&self, offset: usize) -> u32 {
        thin(self.starts.partition_point(|start| at(*start) <= offset))
    }

    #[must_use]
    pub fn title(&self, block: &Block) -> &str {
        self.span(block.first_line, block.first_line).trim_start_matches('#').trim()
    }

    #[must_use]
    pub fn unders(&self, lines: &[u32]) -> Vec<Vec<&str>> {
        let headings = self.blocks.iter().filter_map(|block| match block.kind {
            Kind::Heading(level) => Some(Heading { level, line: block.first_line, title: self.title(block) }),
            _ => None,
        });
        paths(headings, lines)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading<'a> {
    pub level: u8,
    pub line: u32,
    pub title: &'a str,
}

#[must_use]
pub fn path<'a>(headings: impl Iterator<Item = Heading<'a>>, line: u32) -> Vec<&'a str> {
    paths(headings, &[line]).pop().unwrap_or_default()
}

#[must_use]
pub fn paths<'a>(headings: impl Iterator<Item = Heading<'a>>, lines: &[u32]) -> Vec<Vec<&'a str>> {
    let mut order: Vec<(u32, usize)> = lines.iter().copied().zip(0..).collect();
    order.sort_unstable();
    let mut found = vec![Vec::new(); lines.len()];
    let (mut stack, mut headings): (Vec<(u8, &str)>, _) = (Vec::new(), headings.peekable());
    for (line, index) in order {
        while let Some(heading) = headings.next_if(|heading| heading.line <= line) {
            stack.retain(|(above, _)| *above < heading.level);
            stack.push((heading.level, heading.title));
        }
        found.get_mut(index).into_iter().for_each(|path| *path = stack.iter().map(|(_, title)| *title).collect());
    }
    found
}

#[must_use]
pub fn headed(under: &[impl AsRef<str>], text: &str) -> String {
    let path = under.iter().map(AsRef::as_ref).collect::<Vec<&str>>().join(" > ");
    if path.is_empty() { text.to_owned() } else { format!("{path}\n{text}") }
}

#[must_use]
pub fn key(read: &str) -> [u8; 16] {
    let hash = crate::hash::ContentHash::of(read.as_bytes());
    let (head, _) = hash.bytes().split_first_chunk::<16>().unwrap_or((&[0; 16], &[]));
    *head
}

#[must_use]
pub fn told(error: impl std::fmt::Display) -> String {
    error.to_string()
}
