use crate::text::{Block, Converted, Kind};

const MOST_LEVEL: usize = 6;
const CODE_INDENT: usize = 4;
const LEAST_FENCE: usize = 3;

#[derive(Clone, Copy)]
struct Fence {
    mark: char,
    length: usize,
}

#[must_use]
pub fn plain(text: &str) -> Converted {
    let laid = Converted::laid(text);
    let blocks = paragraphs(&laid, 1, Vec::new());
    laid.blocked(blocks)
}

#[must_use]
pub fn titled(title: &str, body: &str) -> Converted {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return plain(body);
    }
    let laid = Converted::laid(&if body.is_empty() { title } else { format!("{title}\n\n{body}") });
    let heading = Block { kind: Kind::Heading(1), first_line: 1, last_line: 1, place: None, marked: false };
    let blocks = paragraphs(&laid, 2, vec![heading]);
    laid.blocked(blocks)
}

#[must_use]
pub fn markdown(text: &str) -> Converted {
    let laid = Converted::laid(text);
    let mut parser = Parser::default();
    for number in 1..=laid.lines() {
        parser.mark(number, laid.span(number, number));
    }
    let blocks = parser.finish();
    laid.blocked(blocks)
}

fn paragraphs(laid: &Converted, from: u32, blocks: Vec<Block>) -> Vec<Block> {
    let mut parser = Parser { blocks, ..Parser::default() };
    for number in from..=laid.lines() {
        parser.plain(number, laid.span(number, number));
    }
    parser.finish()
}

#[derive(Default)]
struct Parser {
    blocks: Vec<Block>,
    open: Option<Block>,
    fence: Option<Fence>,
}

impl Parser {
    fn close(&mut self) {
        self.blocks.extend(self.open.take());
    }

    fn extend(&mut self, kind: Kind, number: u32) {
        if let Some(block) = self.open.as_mut().filter(|block| block.kind == kind) {
            block.last_line = number;
            return;
        }
        self.close();
        self.open = Some(Block { kind, first_line: number, last_line: number, place: None, marked: false });
    }

    fn plain(&mut self, number: u32, line: &str) {
        if line.trim().is_empty() {
            self.close();
        } else {
            self.extend(Kind::Paragraph, number);
        }
    }

    fn mark(&mut self, number: u32, line: &str) {
        let text = line.trim_start();
        if let Some(open) = self.fence {
            self.extend(Kind::Code, number);
            if closes(open, line) {
                self.fence = None;
                self.close();
            }
        } else if let Some(open) = fence(line) {
            self.close();
            self.extend(Kind::Code, number);
            self.fence = Some(open);
        } else if let Some(level) = heading(line) {
            self.close();
            self.extend(Kind::Heading(level), number);
            self.close();
        } else if item(text) {
            self.close();
            self.extend(Kind::Item, number);
        } else if text.is_empty() {
            self.close();
        } else {
            self.extend(self.continued(text), number);
        }
    }

    fn continued(&self, text: &str) -> Kind {
        if text.starts_with('|') {
            Kind::Table
        } else if self.open.as_ref().is_some_and(|open| open.kind == Kind::Item) {
            Kind::Item
        } else {
            Kind::Paragraph
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.close();
        self.blocks
    }
}

fn unindented(line: &str) -> Option<&str> {
    let text = line.trim_start_matches([' ', '\t']);
    let lead = line.get(..line.len().saturating_sub(text.len())).unwrap_or_default();
    (!lead.contains('\t') && lead.len() < CODE_INDENT).then_some(text)
}

fn fence(line: &str) -> Option<Fence> {
    let text = unindented(line)?;
    let mark = text.chars().next().filter(|mark| matches!(mark, '`' | '~'))?;
    let length = text.chars().take_while(|letter| *letter == mark).count();
    let info = text.get(length..).unwrap_or_default();
    (length >= LEAST_FENCE && !(mark == '`' && info.contains('`'))).then_some(Fence { mark, length })
}

fn closes(open: Fence, line: &str) -> bool {
    let Some(text) = unindented(line) else { return false };
    let length = text.chars().take_while(|letter| *letter == open.mark).count();
    length >= open.length && text.get(length..).is_some_and(|rest| rest.trim().is_empty())
}

fn heading(line: &str) -> Option<u8> {
    let text = unindented(line)?;
    let marks = text.bytes().take_while(|byte| *byte == b'#').count();
    let rest = text.get(marks..).unwrap_or_default();
    let level = (1..=MOST_LEVEL).zip(1_u8..).find_map(|(count, level)| (count == marks).then_some(level))?;
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then_some(level)
}

fn item(text: &str) -> bool {
    let bullet = ["- ", "* ", "+ "].iter().any(|mark| text.starts_with(mark));
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let rest = text.get(digits..).unwrap_or_default();
    bullet || (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") ")))
}
