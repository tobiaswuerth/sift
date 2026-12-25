use crate::lines::reader_tables::{TABLE_END, TABLE_START, html_table, readable};

const PICTURED: [&str; 4] = ["image", "chart", "header_image", "footer_image"];
const PAGE_NUMBER_BLOCK: &str = "page_number";
const CODE_BLOCK: &str = "code";
const FURTHER: char = '+';
const BOX_SIDES: usize = 4;
const BLOCK_BREAK: &str = "\n\n";

struct BlockMark<'a> {
    label: &'a str,
    further: bool,
    said: &'a str,
}

#[derive(Default)]
struct SaidBlock<'a> {
    label: &'a str,
    further: bool,
    lines: Vec<&'a str>,
}

fn block_mark(line: &str) -> Option<BlockMark<'_>> {
    let (named, after) = line.strip_prefix("![")?.split_once("](")?;
    let (sides, said) = after.split_once(')')?;
    let label = named.trim_end_matches(FURTHER);
    let known = !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_');
    let sides: Vec<&str> = sides.split(',').collect();
    let boxed = sides.len() == BOX_SIDES
        && sides.iter().all(|side| !side.is_empty() && side.bytes().all(|byte| byte.is_ascii_digit()));
    (known && boxed).then_some(BlockMark { label, further: label.len() < named.len(), said: said.trim_start() })
}

fn cut_mark(line: &str) -> bool {
    line == "!" || (line.starts_with("![") && !line.contains(')'))
}

fn blocks(written: &str) -> Vec<SaidBlock<'_>> {
    let mut lines: Vec<&str> = written.trim_end().lines().collect();
    lines.pop_if(|last| cut_mark(last.trim()));
    let (mut blocks, mut open) = (Vec::new(), SaidBlock::default());
    for line in lines {
        match block_mark(line.trim_start()) {
            Some(BlockMark { label, further, said }) => {
                blocks.push(std::mem::replace(&mut open, SaidBlock { label, further, lines: vec![said] }));
            }
            None => open.lines.push(line),
        }
    }
    blocks.push(open);
    blocks
}

fn unmarked<'a>(line: &'a str, label: &str) -> &'a str {
    let mut left = line;
    loop {
        let bare = left.trim_start();
        let titled = bare.trim_start_matches('#');
        let opened = titled.is_empty() || titled.starts_with(char::is_whitespace);
        let heading = label != CODE_BLOCK && titled.len() < bare.len() && opened;
        let plain = if heading { titled.trim_start() } else { bare };
        let said = block_mark(plain).map_or(plain, |mark| mark.said);
        if said.len() == bare.len() {
            return left;
        }
        left = said;
    }
}

fn shown(said: &str) -> String {
    let told = readable(said).split_whitespace().collect::<Vec<&str>>().join(" ");
    let told = told.replace('[', "\\[").replace(']', "\\]");
    if told.is_empty() { told } else { format!("![{told}]()") }
}

impl SaidBlock<'_> {
    fn words(&self, said: &str) -> String {
        let told = readable(said);
        let lines = told.lines().map(|line| unmarked(line.trim_end(), self.label));
        lines.collect::<Vec<&str>>().join("\n").trim().to_owned()
    }

    fn written(&self) -> String {
        let said = self.lines.join("\n");
        if PICTURED.contains(&self.label) && !said.contains(TABLE_START) {
            return shown(&said);
        }
        let (mut parts, mut rest) = (Vec::new(), said.as_str());
        while let Some((before, table)) = rest.split_once(TABLE_START) {
            let (cells, after) = table.split_once(TABLE_END).unwrap_or((table, ""));
            parts.extend([self.words(before), html_table(cells)]);
            rest = after;
        }
        parts.push(self.words(rest));
        parts.retain(|part| !part.is_empty());
        parts.join(BLOCK_BREAK)
    }
}

#[must_use]
pub fn described(written: &str) -> Option<String> {
    let blocks = blocks(written);
    if blocks.len() < 2 {
        return None;
    }
    let mut text = String::new();
    for block in blocks.iter().filter(|block| block.label != PAGE_NUMBER_BLOCK) {
        let said = block.written();
        if !text.is_empty() && !said.is_empty() {
            text.push_str(if block.further { "\n" } else { BLOCK_BREAK });
        }
        text.push_str(&said);
    }
    Some(text)
}

#[must_use]
pub fn described_text(written: &str) -> String {
    described(written).unwrap_or_else(|| written.trim().to_owned())
}
