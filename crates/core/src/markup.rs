use crate::text::{Block, Converted, Kind};

const MOST_LEVEL: usize = 6;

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
    let heading = Block { kind: Kind::Heading(1), first_line: 1, last_line: 1 };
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
    fence: Option<&'static str>,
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
        self.open = Some(Block { kind, first_line: number, last_line: number });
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
        if let Some(fence) = self.fence {
            self.extend(Kind::Code, number);
            if text.starts_with(fence) {
                self.fence = None;
                self.close();
            }
        } else if let Some(fence) = ["```", "~~~"].into_iter().find(|fence| text.starts_with(fence)) {
            self.close();
            self.extend(Kind::Code, number);
            self.fence = Some(fence);
        } else if let Some(level) = heading(text) {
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
        } else if self.open.is_some_and(|open| open.kind == Kind::Item) {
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

fn heading(text: &str) -> Option<u8> {
    let marks = text.bytes().take_while(|byte| *byte == b'#').count();
    let rest = text.get(marks..).unwrap_or_default();
    let level = (1..=MOST_LEVEL).zip(1_u8..).find_map(|(count, level)| (count == marks).then_some(level))?;
    (rest.is_empty() || rest.starts_with(' ')).then_some(level)
}

fn item(text: &str) -> bool {
    let bullet = ["- ", "* ", "+ "].iter().any(|mark| text.starts_with(mark));
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let rest = text.get(digits..).unwrap_or_default();
    bullet || (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") ")))
}
