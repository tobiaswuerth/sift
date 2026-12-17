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
    fields: Vec<(String, String)>,
}

impl Converted {
    #[must_use]
    pub fn laid(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
        let after = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n').map(|(place, _)| place + 1);
        let starts = [0].into_iter().chain(after).filter(|start| *start < text.len()).map(thin).collect();
        Self { text, starts, blocks: Vec::new(), fields: Vec::new() }
    }

    #[must_use]
    pub fn blocked(mut self, blocks: Vec<Block>) -> Self {
        self.blocks = blocks;
        self
    }

    #[must_use]
    pub fn fielded(mut self, fields: Vec<(String, String)>) -> Self {
        self.fields = fields;
        self
    }

    #[must_use]
    pub fn fields(&self) -> &[(String, String)] {
        &self.fields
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
    pub fn under(&self, line: u32) -> Vec<&str> {
        let headings = self.blocks.iter().filter_map(|block| match block.kind {
            Kind::Heading(level) => Some((level, block.first_line, self.title(block))),
            _ => None,
        });
        path(headings, line)
    }
}

pub fn path<'a>(headings: impl Iterator<Item = (u8, u32, &'a str)>, line: u32) -> Vec<&'a str> {
    let mut path: Vec<(u8, &str)> = Vec::new();
    for (level, _, title) in headings.take_while(|(_, first, _)| *first <= line) {
        path.retain(|(above, _)| *above < level);
        path.push((level, title));
    }
    path.into_iter().map(|(_, title)| title).collect()
}
