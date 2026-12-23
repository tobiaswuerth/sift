use crate::front_matter;
use crate::text::{BYTE_ORDER_MARK, Block, Converted, Kind, signed};

const MOST_LEVEL: usize = 6;
const CODE_INDENT: usize = 4;
const LEAST_FENCE: usize = 3;

#[derive(Clone, Copy)]
struct Fence {
    mark: char,
    length: usize,
    indent: usize,
}

#[must_use]
pub fn plain(text: &str) -> Converted {
    let laid = Converted::laid(text);
    let blocks = paragraphs(&laid, 1, Vec::new());
    laid.blocked(blocks)
}

#[must_use]
pub fn titled(title: &str, body: &str) -> Converted {
    let title = title.replace(BYTE_ORDER_MARK, "").split_whitespace().collect::<Vec<_>>().join(" ");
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
    let led = front_matter::read(laid.text()).map_or(0, |front| front.lines);
    for number in 1..=led {
        parser.extend(Kind::Paragraph, number);
    }
    parser.close();
    for number in led.saturating_add(1)..=laid.lines() {
        parser.mark(number, laid.span(number, number));
    }
    let blocks = parser.finish();
    signed(laid.blocked(blocks))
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
        let Some(open) = self.fence.take().filter(|open| !leaves(*open, line)) else {
            return self.mark_outside(number, line);
        };
        self.extend(Kind::Code, number);
        if closes(open, line) {
            self.close();
        } else {
            self.fence = Some(open);
        }
    }

    fn mark_outside(&mut self, number: u32, line: &str) {
        let text = line.trim_start();
        if let Some(open) = fence(line).or_else(|| listed_fence(line)) {
            self.close();
            self.extend(Kind::Code, number);
            self.fence = Some(open);
        } else if let Some(level) = heading(line) {
            self.close();
            self.extend(Kind::Heading(level), number);
            self.close();
        } else if item_mark(text).is_some() {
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

fn indent(line: &str) -> usize {
    let lead = line.chars().take_while(|letter| matches!(letter, ' ' | '\t'));
    lead.fold(0, |columns: usize, letter| {
        let next = columns.saturating_add(1);
        if letter == '\t' { next.next_multiple_of(CODE_INDENT) } else { next }
    })
}

fn unindented(line: &str) -> Option<&str> {
    (indent(line) < CODE_INDENT).then(|| line.trim_start_matches([' ', '\t']))
}

fn fence(line: &str) -> Option<Fence> {
    let text = unindented(line)?;
    let mark = text.chars().next().filter(|mark| matches!(mark, '`' | '~'))?;
    let length = text.chars().take_while(|letter| *letter == mark).count();
    let info = text.get(length..).unwrap_or_default();
    (length >= LEAST_FENCE && !(mark == '`' && info.contains('`'))).then_some(Fence { mark, length, indent: 0 })
}

fn listed_fence(line: &str) -> Option<Fence> {
    let text = line.trim_start_matches([' ', '\t']);
    let inside = text.get(item_mark(text)?..)?;
    let before = text.len().saturating_sub(inside.len()).saturating_add(indent(inside));
    fence(inside).map(|open| Fence { indent: indent(line).saturating_add(before), ..open })
}

fn leaves(open: Fence, line: &str) -> bool {
    !line.trim().is_empty() && indent(line) < open.indent
}

fn closes(open: Fence, line: &str) -> bool {
    if indent(line) >= open.indent.saturating_add(CODE_INDENT) {
        return false;
    }
    let text = line.trim_start_matches([' ', '\t']);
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

fn item_mark(text: &str) -> Option<usize> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let marks = if digits == 0 { ["- ", "* ", "+ "].as_slice() } else { [". ", ") "].as_slice() };
    let rest = text.get(digits..).unwrap_or_default();
    marks.iter().find(|mark| rest.starts_with(**mark)).map(|mark| digits.saturating_add(mark.len()))
}
