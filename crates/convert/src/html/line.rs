use sift_core::text::Kind;

use super::entities::plain;
use super::fonts::PageFonts;
use crate::raised::RunHeight;

const BOXES: [&str; 6] = ["svg", "select", "iframe", "video", "audio", "canvas"];

#[derive(Default)]
pub(super) struct ShownLine {
    text: String,
    gap: bool,
    described: bool,
    pub(super) height: RunHeight,
    pub(super) fonts: PageFonts,
}

impl ShownLine {
    pub(super) fn say(&mut self, said: &str, kind: Option<Kind>) {
        self.write(&self.fonts.drawn(plain(said)), kind);
    }

    pub(super) fn describe(&mut self, picture: &str, kind: Option<Kind>) {
        let told = plain(picture);
        if !told.trim().is_empty() {
            self.described = true;
            self.write(told.trim(), kind);
            self.described = true;
        }
    }

    pub(super) fn make_room(&mut self, name: &str) {
        if BOXES.iter().any(|known| name.eq_ignore_ascii_case(known)) {
            self.spell(' ');
        }
    }

    pub(super) fn turn(&mut self) {
        self.gap = false;
        self.text.push('\n');
    }

    pub(super) fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub(super) fn finish(&mut self) -> String {
        std::mem::take(self).text
    }

    fn write(&mut self, plain: &str, kind: Option<Kind>) {
        let joins = |text: &str| text.ends_with(char::is_alphanumeric) && plain.starts_with(char::is_alphanumeric);
        if std::mem::take(&mut self.described) && !self.gap && joins(&self.text) {
            self.text.push(' ');
        }
        let before = if self.gap { "" } else { self.text.as_str() };
        let shown = self.height.written(before, plain);
        if kind == Some(Kind::Code) {
            self.text.push_str(&shown);
        } else {
            shown.chars().for_each(|letter| self.spell(letter));
        }
    }

    fn spell(&mut self, letter: char) {
        if letter.is_whitespace() {
            self.gap = !self.text.is_empty() && !self.text.ends_with('\n');
            return;
        }
        if std::mem::take(&mut self.gap) {
            self.text.push(' ');
        }
        self.text.push(letter);
    }
}
