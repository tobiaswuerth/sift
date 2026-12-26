const LINE_ENDS: &[&str] = &["\r\n", "\n"];

pub struct Cursor<'text> {
    pub rest: &'text str,
}

impl Cursor<'_> {
    pub fn took(&mut self, mark: &str) -> bool {
        let after = self.rest.strip_prefix(mark);
        self.rest = after.unwrap_or(self.rest);
        after.is_some()
    }

    pub fn letter(&mut self) -> Option<char> {
        let letter = self.rest.chars().next()?;
        self.rest = self.rest.strip_prefix(letter).unwrap_or_default();
        Some(letter)
    }

    pub fn skip_to(&mut self, mark: &str) {
        self.rest = self.rest.find(mark).and_then(|at| self.rest.get(at..)).unwrap_or_default();
    }

    pub fn skip_past(&mut self, mark: &str) {
        self.rest = self.rest.split_once(mark).map_or("", |(_, after)| after);
    }

    pub fn continued(&mut self) -> bool {
        LINE_ENDS.iter().any(|end| self.took(end))
    }
}
