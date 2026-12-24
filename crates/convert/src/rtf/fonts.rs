use std::collections::BTreeMap;

use crate::codepage::WESTERN;
use crate::symbols::{PicturedFont, pictured};

const MOST_RTF_FONTS: usize = 1 << 12;
const MOST_FONT_NAME: usize = 64;
const NAME_ENDS: char = ';';

struct RtfCharset {
    number: i32,
    page: u32,
}

const RTF_CHARSETS: &[RtfCharset] = &[
    RtfCharset { number: 0, page: WESTERN },
    RtfCharset { number: 2, page: WESTERN },
    RtfCharset { number: 77, page: 10_000 },
    RtfCharset { number: 128, page: 932 },
    RtfCharset { number: 129, page: 949 },
    RtfCharset { number: 130, page: 1361 },
    RtfCharset { number: 134, page: 936 },
    RtfCharset { number: 136, page: 950 },
    RtfCharset { number: 161, page: 1253 },
    RtfCharset { number: 162, page: 1254 },
    RtfCharset { number: 163, page: 1258 },
    RtfCharset { number: 177, page: 1255 },
    RtfCharset { number: 178, page: 1256 },
    RtfCharset { number: 186, page: 1257 },
    RtfCharset { number: 204, page: 1251 },
    RtfCharset { number: 222, page: 874 },
    RtfCharset { number: 238, page: 1250 },
    RtfCharset { number: 254, page: 437 },
    RtfCharset { number: 255, page: 850 },
];

pub(super) struct RtfFonts {
    pages: BTreeMap<i32, u32>,
    signs: BTreeMap<i32, PicturedFont>,
    named: String,
    usual: u32,
    chosen: Option<i32>,
    defined: Option<i32>,
}

impl Default for RtfFonts {
    fn default() -> Self {
        Self {
            pages: BTreeMap::new(),
            signs: BTreeMap::new(),
            named: String::new(),
            usual: WESTERN,
            chosen: None,
            defined: None,
        }
    }
}

impl RtfFonts {
    pub(super) const fn settle(&mut self, usual: u32) {
        self.usual = usual;
    }

    pub(super) const fn choose(&mut self, font: i32) {
        self.chosen = Some(font);
    }

    pub(super) fn define(&mut self, font: i32) {
        self.defined = Some(font);
        self.named.clear();
        self.signs.remove(&font);
    }

    pub(super) fn name(&mut self, text: &str) {
        let Some(font) = self.defined.filter(|_| self.named.len() < MOST_FONT_NAME) else { return };
        self.named.push_str(text);
        let named = self.named.split_once(NAME_ENDS).and_then(|(name, _)| pictured(name));
        if let Some(pictured) = named.filter(|_| self.signs.len() < MOST_RTF_FONTS) {
            self.signs.insert(font, pictured);
        }
    }

    pub(super) fn pictured(&self, font: Option<i32>) -> Option<PicturedFont> {
        self.signs.get(&font.or(self.chosen)?).copied()
    }

    pub(super) fn assign(&mut self, page: u32) {
        let Some(font) = self.defined else { return };
        if self.pages.len() < MOST_RTF_FONTS || self.pages.contains_key(&font) {
            self.pages.insert(font, page);
        }
    }

    pub(super) fn classify(&mut self, charset: i32) {
        if let Some(known) = RTF_CHARSETS.iter().find(|known| known.number == charset) {
            self.assign(known.page);
        }
    }

    pub(super) fn page(&self, font: Option<i32>) -> u32 {
        font.or(self.chosen).and_then(|font| self.pages.get(&font)).copied().unwrap_or(self.usual)
    }
}
