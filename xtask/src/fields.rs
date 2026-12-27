use std::collections::BTreeMap;

const BLANKS: &[char] = &[' ', '\t', '\r', '\n'];
const ENDS: &[u8] = b",:}] \t\r\n";

struct Scan {
    open: usize,
    quoted: bool,
    escaped: bool,
}

impl Scan {
    const fn inside(&self) -> bool {
        self.quoted || self.open > 0
    }

    const fn follow(&mut self, byte: u8) {
        if self.quoted {
            self.quoted = self.escaped || byte != b'"';
            self.escaped = !self.escaped && byte == b'\\';
            return;
        }
        match byte {
            b'"' => self.quoted = true,
            b'{' | b'[' => self.open = self.open.saturating_add(1),
            b'}' | b']' => self.open = self.open.saturating_sub(1),
            _ => {}
        }
    }
}

fn length(text: &str) -> Option<usize> {
    let mut scan = Scan { open: 0, quoted: false, escaped: false };
    for (at, byte) in text.bytes().enumerate() {
        let inside = scan.inside();
        if !inside && ENDS.contains(&byte) {
            return Some(at);
        }
        scan.follow(byte);
        if inside && !scan.inside() {
            return at.checked_add(1);
        }
    }
    (!scan.inside()).then_some(text.len())
}

#[must_use]
pub fn fields(object: &str) -> Option<BTreeMap<String, &str>> {
    let mut found = BTreeMap::new();
    let mut rest = object.trim_matches(BLANKS).strip_prefix('{')?.strip_suffix('}')?.trim_matches(BLANKS);
    while !rest.is_empty() {
        let (name, after) = rest.split_at_checked(length(rest)?)?;
        let said = after.trim_start_matches(BLANKS).strip_prefix(':')?.trim_start_matches(BLANKS);
        let (value, left) = said.split_at_checked(length(said)?)?;
        if !name.starts_with('"') {
            return None;
        }
        if let Ok(name) = serde_json::from_str::<String>(name) {
            found.insert(name, value);
        }
        rest = left.trim_start_matches(BLANKS);
        if !rest.is_empty() {
            rest = rest.strip_prefix(',').filter(|more| !more.is_empty())?.trim_start_matches(BLANKS);
        }
    }
    Some(found)
}
