use std::fmt;
use std::ops::{Range, RangeInclusive};

use encoding_rs::{Encoding, WINDOWS_1252};
use sift_core::text::decoded as marked;

pub(crate) const WESTERN: u32 = 1252;
pub(crate) const UTF_8: u32 = 65001;
pub(crate) const UTF_16: u32 = 1200;
pub(crate) const UTF_16_TURNED: u32 = 1201;
pub(crate) const WIDE_PAGES: &[u32] = &[UTF_16, UTF_16_TURNED];
pub(crate) const MAIL_JAPANESE: u32 = 50220;
const ASCII: u32 = 20127;
const ASCII_BELOW: &[u32] =
    &[720, 737, 775, 852, 855, 857, 858, 860, 861, 862, 863, 865, 869, 1361, 10006, 10029, 51950];
const ESCAPE: u8 = 0x1B;
const SHIFT_OUT: u8 = 0x0E;
const SHIFTED: &[Shifted] = &[
    Shifted { page: MAIL_JAPANESE, shifts: &[SHIFT_OUT] },
    Shifted { page: 50221, shifts: &[SHIFT_OUT] },
    Shifted { page: 50222, shifts: &[SHIFT_OUT] },
    Shifted { page: 50225, shifts: &[ESCAPE, SHIFT_OUT] },
    Shifted { page: 50227, shifts: &[ESCAPE, SHIFT_OUT] },
    Shifted { page: 52936, shifts: b"~" },
];
pub(crate) const UNKNOWN: char = '\u{fffd}';
const CONTROLS: RangeInclusive<char> = '\u{80}'..='\u{9f}';
const WINDOWS: &str = "windows-";
const PRIMARY_LANGUAGE: u32 = 0x3FF;
const HIGH_FROM: usize = 0x80;
const BYTE_ORDER_MARK: char = '\u{feff}';
const TURNED_MARK: &[u8] = &[0xFE, 0xFF];
const NEVER_IN_TEXT: Range<u8> = 0..b'\t';
const PAGE_RADIX: u32 = 10;
const PAGE_STARTS: &[&str] = &["x-cp", "cp", "ibm", "windows-"];
const MOST_SET_NAME: usize = 45;

struct Shifted {
    page: u32,
    shifts: &'static [u8],
}

struct Alphabet {
    page: u32,
    high: &'static str,
}

struct Lettering {
    page: u32,
    label: &'static str,
}

const PAGE_437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
    └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

const PAGE_850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐\
    └┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";

const ALPHABETS: &[Alphabet] = &[Alphabet { page: 437, high: PAGE_437 }, Alphabet { page: 850, high: PAGE_850 }];

const LETTERINGS: &[Lettering] = &[
    Lettering { page: UTF_8, label: "utf-8" },
    Lettering { page: UTF_16, label: "utf-16le" },
    Lettering { page: UTF_16_TURNED, label: "utf-16be" },
    Lettering { page: 866, label: "ibm866" },
    Lettering { page: 874, label: "windows-874" },
    Lettering { page: 932, label: "shift_jis" },
    Lettering { page: 936, label: "gbk" },
    Lettering { page: 949, label: "euc-kr" },
    Lettering { page: 950, label: "big5" },
    Lettering { page: 1250, label: "windows-1250" },
    Lettering { page: 1251, label: "windows-1251" },
    Lettering { page: 1252, label: "windows-1252" },
    Lettering { page: 1253, label: "windows-1253" },
    Lettering { page: 1254, label: "windows-1254" },
    Lettering { page: 1255, label: "windows-1255" },
    Lettering { page: 1256, label: "windows-1256" },
    Lettering { page: 1257, label: "windows-1257" },
    Lettering { page: 1258, label: "windows-1258" },
    Lettering { page: 10000, label: "macintosh" },
    Lettering { page: 10007, label: "x-mac-cyrillic" },
    Lettering { page: 20866, label: "koi8-r" },
    Lettering { page: 20932, label: "euc-jp" },
    Lettering { page: 20936, label: "gbk" },
    Lettering { page: 20949, label: "euc-kr" },
    Lettering { page: 21866, label: "koi8-u" },
    Lettering { page: 28591, label: "iso-8859-1" },
    Lettering { page: 28592, label: "iso-8859-2" },
    Lettering { page: 28593, label: "iso-8859-3" },
    Lettering { page: 28594, label: "iso-8859-4" },
    Lettering { page: 28595, label: "iso-8859-5" },
    Lettering { page: 28596, label: "iso-8859-6" },
    Lettering { page: 28597, label: "iso-8859-7" },
    Lettering { page: 28598, label: "iso-8859-8" },
    Lettering { page: 28599, label: "iso-8859-9" },
    Lettering { page: 28600, label: "iso-8859-10" },
    Lettering { page: 28603, label: "iso-8859-13" },
    Lettering { page: 28604, label: "iso-8859-14" },
    Lettering { page: 28605, label: "iso-8859-15" },
    Lettering { page: 28606, label: "iso-8859-16" },
    Lettering { page: 38598, label: "iso-8859-8-i" },
    Lettering { page: MAIL_JAPANESE, label: "iso-2022-jp" },
    Lettering { page: 50221, label: "iso-2022-jp" },
    Lettering { page: 50222, label: "iso-2022-jp" },
    Lettering { page: 51932, label: "euc-jp" },
    Lettering { page: 51936, label: "gbk" },
    Lettering { page: 51949, label: "euc-kr" },
    Lettering { page: 54936, label: "gb18030" },
];

const SET_ALIASES: &[Lettering] = &[
    Lettering { page: 949, label: "ks_c_5601" },
    Lettering { page: 50225, label: "iso-2022-kr" },
    Lettering { page: 50225, label: "csiso2022kr" },
    Lettering { page: 50227, label: "iso-2022-cn" },
    Lettering { page: 50227, label: "iso-2022-cn-ext" },
    Lettering { page: 51950, label: "euc-tw" },
    Lettering { page: 51950, label: "x-euc-tw" },
    Lettering { page: 52936, label: "hz-gb-2312" },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UnreadSet {
    Page(u32),
    Label(String),
}

impl fmt::Display for UnreadSet {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page(page) => write!(shown, "the code page {page}, which is not read"),
            Self::Label(label) => {
                let start: String = label.chars().take(MOST_SET_NAME).collect();
                write!(shown, "the character set {start}, which is not read")
            }
        }
    }
}

pub(crate) fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16_lossy(&units)
}

pub(crate) fn read(page: u32, bytes: &[u8]) -> Result<String, UnreadSet> {
    decoded(page, bytes).ok_or(UnreadSet::Page(page))
}

pub(crate) fn decoded(page: u32, bytes: &[u8]) -> Option<String> {
    if shifted(page).is_some_and(|set| bytes.iter().any(|byte| set.shifts.contains(byte))) {
        return None;
    }
    match page {
        UTF_16 => Some(unmarked(&wide(bytes))),
        UTF_8 => Some(utf8(bytes)),
        ASCII => Some(bytes.iter().map(|byte| if byte.is_ascii() { char::from(*byte) } else { UNKNOWN }).collect()),
        _ => {
            let encoding = LETTERINGS.iter().find(|lettering| lettering.page == page).and_then(encoding);
            let alphabet = || ALPHABETS.iter().find(|alphabet| alphabet.page == page);
            encoding
                .map(|encoding| lettered(encoding, bytes))
                .or_else(|| alphabet().map(|alphabet| spelled(alphabet.high, bytes)))
                .or_else(|| plain(page, bytes).then(|| western(bytes)))
        }
    }
}

pub(crate) fn utf8(bytes: &[u8]) -> String {
    let mut letters = 0_usize;
    let mut broken = 0_usize;
    for chunk in bytes.utf8_chunks() {
        letters = letters.saturating_add(chunk.valid().chars().filter(|letter| !letter.is_ascii()).count());
        broken = broken.saturating_add(usize::from(!chunk.invalid().is_empty()));
    }
    if broken > letters { western(bytes) } else { unmarked(&String::from_utf8_lossy(bytes)) }
}

fn encoding(lettering: &Lettering) -> Option<&'static Encoding> {
    Encoding::for_label(lettering.label.as_bytes())
}

fn lettered(encoding: &'static Encoding, bytes: &[u8]) -> String {
    let (text, _) = encoding.decode_without_bom_handling(bytes);
    let undefined = |letter: char| CONTROLS.contains(&letter);
    if encoding.name().starts_with(WINDOWS) && text.contains(undefined) {
        return text.replace(undefined, UNKNOWN.encode_utf8(&mut [0; 4]));
    }
    text.into_owned()
}

pub(crate) fn of_label(label: &str) -> Option<u32> {
    let lower = label.to_ascii_lowercase();
    let known = Encoding::for_label(lower.as_bytes());
    let lettered = LETTERINGS.iter().find(|lettering| known.is_some() && encoding(lettering) == known);
    let named = || SET_ALIASES.iter().find(|lettering| lettering.label == lower);
    let figures = || PAGE_STARTS.iter().find_map(|start| lower.strip_prefix(start)).and_then(numbered);
    let page = lettered.or_else(named).map(|lettering| lettering.page).or_else(figures);
    page.filter(|page| decoded(*page, &[]).is_some())
}

fn numbered(figures: &str) -> Option<u32> {
    figures
        .chars()
        .try_fold(0_u32, |value, figure| value.checked_mul(PAGE_RADIX)?.checked_add(figure.to_digit(PAGE_RADIX)?))
}

fn shifted(page: u32) -> Option<&'static Shifted> {
    SHIFTED.iter().find(|shifted| shifted.page == page)
}

fn plain(page: u32, bytes: &[u8]) -> bool {
    bytes.is_ascii() && (shifted(page).is_some() || ASCII_BELOW.contains(&page))
}

pub(crate) fn paired(bytes: &[u8]) -> bool {
    let end = bytes.iter().rposition(|byte| *byte != 0).map_or(0, |last| last.saturating_add(1));
    let telling = bytes.get(..end).unwrap_or_default().iter().any(|byte| NEVER_IN_TEXT.contains(byte));
    telling && bytes.len().is_multiple_of(2) && !bytes.starts_with(TURNED_MARK)
}

struct Locale {
    language: u32,
    page: u32,
}

const LOCALES: &[Locale] = &[
    Locale { language: 0x0404, page: 950 },
    Locale { language: 0x0C04, page: 950 },
    Locale { language: 0x1404, page: 950 },
    Locale { language: 0x0804, page: 936 },
    Locale { language: 0x1004, page: 936 },
    Locale { language: 0x0C1A, page: 1251 },
    Locale { language: 0x1C1A, page: 1251 },
    Locale { language: 0x082C, page: 1251 },
    Locale { language: 0x0843, page: 1251 },
    Locale { language: 0x01, page: 1256 },
    Locale { language: 0x02, page: 1251 },
    Locale { language: 0x05, page: 1250 },
    Locale { language: 0x08, page: 1253 },
    Locale { language: 0x0D, page: 1255 },
    Locale { language: 0x0E, page: 1250 },
    Locale { language: 0x11, page: 932 },
    Locale { language: 0x12, page: 949 },
    Locale { language: 0x15, page: 1250 },
    Locale { language: 0x18, page: 1250 },
    Locale { language: 0x19, page: 1251 },
    Locale { language: 0x1A, page: 1250 },
    Locale { language: 0x1B, page: 1250 },
    Locale { language: 0x1C, page: 1250 },
    Locale { language: 0x1E, page: 874 },
    Locale { language: 0x1F, page: 1254 },
    Locale { language: 0x20, page: 1256 },
    Locale { language: 0x22, page: 1251 },
    Locale { language: 0x23, page: 1251 },
    Locale { language: 0x24, page: 1250 },
    Locale { language: 0x25, page: 1257 },
    Locale { language: 0x26, page: 1257 },
    Locale { language: 0x27, page: 1257 },
    Locale { language: 0x29, page: 1256 },
    Locale { language: 0x2A, page: 1258 },
    Locale { language: 0x2C, page: 1254 },
    Locale { language: 0x2F, page: 1251 },
    Locale { language: 0x3F, page: 1251 },
    Locale { language: 0x40, page: 1251 },
    Locale { language: 0x43, page: 1254 },
    Locale { language: 0x44, page: 1251 },
    Locale { language: 0x50, page: 1251 },
];

pub(crate) fn of_locale(locale: u32) -> u32 {
    let named = |language: u32| LOCALES.iter().find(|known| known.language == language).map(|known| known.page);
    named(locale).or_else(|| named(locale & PRIMARY_LANGUAGE)).unwrap_or(WESTERN)
}

fn unmarked(text: &str) -> String {
    text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text).to_owned()
}

pub(crate) fn unstated(bytes: &[u8]) -> String {
    marked(bytes).unwrap_or_else(|| utf8(bytes))
}

pub(crate) fn western(bytes: &[u8]) -> String {
    lettered(WINDOWS_1252, bytes)
}

fn spelled(high: &str, bytes: &[u8]) -> String {
    let letters: Vec<char> = high.chars().collect();
    let above = |byte: u8| usize::from(byte).checked_sub(HIGH_FROM).and_then(|place| letters.get(place)).copied();
    bytes.iter().map(|byte| above(*byte).unwrap_or_else(|| char::from(*byte))).collect()
}
