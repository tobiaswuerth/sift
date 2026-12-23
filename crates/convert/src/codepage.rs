use std::ops::Range;

pub(crate) const WESTERN: u32 = 1252;
pub(crate) const UTF_8: u32 = 65001;
pub(crate) const UTF_16: u32 = 1200;
const ASCII: u32 = 20127;
const ASCII_BELOW: &[u32] = &[
    720, 737, 775, 852, 855, 857, 858, 860, 861, 862, 863, 865, 869, 932, 936, 949, 950, 1361, 10006, 10007, 10029,
    20932, 20936, 20949, 28593, 28596, 28598, 28600, 38598, 51932, 51936, 51949, 51950, 54936,
];
const ESCAPE: u8 = 0x1B;
const SHIFT_OUT: u8 = 0x0E;
const SHIFTED: &[Shifted] = &[
    Shifted { page: 50220, shifts: &[ESCAPE, SHIFT_OUT] },
    Shifted { page: 50221, shifts: &[ESCAPE, SHIFT_OUT] },
    Shifted { page: 50222, shifts: &[ESCAPE, SHIFT_OUT] },
    Shifted { page: 50225, shifts: &[ESCAPE, SHIFT_OUT] },
    Shifted { page: 52936, shifts: b"~" },
];
pub(crate) const ESCAPED: char = '\u{1b}';
pub(crate) const UNKNOWN: char = '\u{fffd}';
const PRIMARY_LANGUAGE: u32 = 0x3FF;
const HIGH_FROM: usize = 0x80;
const BYTE_ORDER_MARK: char = '\u{feff}';
const TURNED_MARK: &[u8] = &[0xFE, 0xFF];
const NEVER_IN_TEXT: Range<u8> = 0..b'\t';

struct Shifted {
    page: u32,
    shifts: &'static [u8],
}

struct Alphabet {
    page: u32,
    high: &'static str,
}

const PAGE_437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
    └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
const PAGE_850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐\
    └┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";
const PAGE_866: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
    └┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}";
const PAGE_874: &str = "€\u{fffd}\u{fffd}\u{fffd}\u{fffd}…\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}กขฃคฅฆงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟ\
    ภมยรฤลฦวศษสหฬอฮฯะ\u{e31}าำ\u{e34}\u{e35}\u{e36}\u{e37}\u{e38}\u{e39}\u{e3a}\u{fffd}\u{fffd}\u{fffd}\u{fffd}฿เแโใไๅๆ\u{e47}\u{e48}\u{e49}\u{e4a}\u{e4b}\u{e4c}\u{e4d}\u{e4e}๏๐๑๒๓๔๕๖๗๘๙๚๛\u{fffd}\u{fffd}\u{fffd}\u{fffd}";
const PAGE_1250: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľż\
    ŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const PAGE_1251: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{fffd}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕї\
    АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя";
const PAGE_1252: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}Ž\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}žŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
    ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const PAGE_1253: &str = "€\u{fffd}‚ƒ„…†‡\u{fffd}‰\u{fffd}‹\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}΅Ά£¤¥¦§¨©\u{fffd}«¬\u{ad}®―°±²³΄µ¶·ΈΉΊ»Ό½ΎΏ\
    ΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\u{fffd}ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\u{fffd}";
const PAGE_1254: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}\u{fffd}Ÿ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
    ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ";
const PAGE_1255: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰\u{fffd}‹\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—˜™\u{fffd}›\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}¡¢£₪¥¦§¨©×«¬\u{ad}®¯°±²³´µ¶·¸¹÷»¼½¾¿\
    \u{5b0}\u{5b1}\u{5b2}\u{5b3}\u{5b4}\u{5b5}\u{5b6}\u{5b7}\u{5b8}\u{5b9}\u{5ba}\u{5bb}\u{5bc}\u{5bd}־\u{5bf}׀\u{5c1}\u{5c2}׃װױײ׳״\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}אבגדהוזחטיךכלםמןנסעףפץצקרשת\u{fffd}\u{fffd}\u{200e}\u{200f}\u{fffd}";
const PAGE_1256: &str = "€پ‚ƒ„…†‡ˆ‰ٹ‹Œچژڈگ‘’“”•–—ک™ڑ›œ\u{200c}\u{200d}ں\u{a0}،¢£¤¥¦§¨©ھ«¬\u{ad}®¯°±²³´µ¶·¸¹؛»¼½¾؟\
    ہءآأؤإئابةتثجحخدذرزسشصض×طظعغـفقكàلâمنهوçèéêëىيîï\u{64b}\u{64c}\u{64d}\u{64e}ô\u{64f}\u{650}÷\u{651}ù\u{652}ûü\u{200e}\u{200f}ے";
const PAGE_1257: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰\u{fffd}‹\u{fffd}¨ˇ¸\u{fffd}‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}¯˛\u{fffd}\u{a0}\u{fffd}¢£¤\u{fffd}¦§Ø©Ŗ«¬\u{ad}®Æ°±²³´µ¶·ø¹ŗ»¼½¾æ\
    ĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž˙";
const PAGE_1258: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰\u{fffd}‹Œ\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—˜™\u{fffd}›œ\u{fffd}\u{fffd}Ÿ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
    ÀÁÂĂÄÅÆÇÈÉÊË\u{300}ÍÎÏĐÑ\u{309}ÓÔƠÖ×ØÙÚÛÜƯ\u{303}ßàáâăäåæçèéêë\u{301}íîïđñ\u{323}óôơö÷øùúûüư₫ÿ";
const PAGE_10000: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø\
    ¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
const PAGE_20866: &str = "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷═║╒ё╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡Ё╢╣╤╥╦╧╨╩╪╫╬©\
    юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";
const PAGE_21866: &str = "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷═║╒ёє╔ії╗╘╙╚╛ґ╝╞╟╠╡ЁЄ╣ІЇ╦╧╨╩╪Ґ╬©\
    юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";
const PAGE_28591: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
    ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const PAGE_28592: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žż\
    ŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const PAGE_28594: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ĄĸŖ¤ĨĻ§¨ŠĒĢŦ\u{ad}Ž¯°ą˛ŗ´ĩļˇ¸šēģŧŊžŋ\
    ĀÁÂÃÄÅÆĮČÉĘËĖÍÎĪĐŅŌĶÔÕÖ×ØŲÚÛÜŨŪßāáâãäåæįčéęëėíîīđņōķôõö÷øųúûüũū˙";
const PAGE_28595: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ЁЂЃЄЅІЇЈЉЊЋЌ\u{ad}ЎЏАБВГДЕЖЗИЙКЛМНОП\
    РСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя№ёђѓєѕіїјљњћќ§ўџ";
const PAGE_28597: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}‘’£€₯¦§¨©ͺ«¬\u{ad}\u{fffd}―°±²³΄΅Ά·ΈΉΊ»Ό½ΎΏ\
    ΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\u{fffd}ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\u{fffd}";
const PAGE_28599: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿\
    ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ";
const PAGE_28603: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}”¢£¤„¦§Ø©Ŗ«¬\u{ad}®Æ°±²³“µ¶·ø¹ŗ»¼½¾æ\
    ĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž’";
const PAGE_28605: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£€¥Š§š©ª«¬\u{ad}®¯°±²³Žµ¶·ž¹º»ŒœŸ¿\
    ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";

const ALPHABETS: &[Alphabet] = &[
    Alphabet { page: 437, high: PAGE_437 },
    Alphabet { page: 850, high: PAGE_850 },
    Alphabet { page: 866, high: PAGE_866 },
    Alphabet { page: 874, high: PAGE_874 },
    Alphabet { page: 1250, high: PAGE_1250 },
    Alphabet { page: 1251, high: PAGE_1251 },
    Alphabet { page: 1252, high: PAGE_1252 },
    Alphabet { page: 1253, high: PAGE_1253 },
    Alphabet { page: 1254, high: PAGE_1254 },
    Alphabet { page: 1255, high: PAGE_1255 },
    Alphabet { page: 1256, high: PAGE_1256 },
    Alphabet { page: 1257, high: PAGE_1257 },
    Alphabet { page: 1258, high: PAGE_1258 },
    Alphabet { page: 10000, high: PAGE_10000 },
    Alphabet { page: 20866, high: PAGE_20866 },
    Alphabet { page: 21866, high: PAGE_21866 },
    Alphabet { page: 28591, high: PAGE_28591 },
    Alphabet { page: 28592, high: PAGE_28592 },
    Alphabet { page: 28594, high: PAGE_28594 },
    Alphabet { page: 28595, high: PAGE_28595 },
    Alphabet { page: 28597, high: PAGE_28597 },
    Alphabet { page: 28599, high: PAGE_28599 },
    Alphabet { page: 28603, high: PAGE_28603 },
    Alphabet { page: 28605, high: PAGE_28605 },
];

pub(crate) fn wide(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16_lossy(&units)
}

pub(crate) fn unread(page: u32) -> String {
    format!("is written in the code page {page}, which is not read")
}

pub(crate) fn decoded(page: u32, bytes: &[u8]) -> Option<String> {
    match page {
        UTF_16 => Some(unmarked(&wide(bytes))),
        UTF_8 => Some(unmarked(&String::from_utf8_lossy(bytes))),
        ASCII => Some(bytes.iter().map(|byte| if byte.is_ascii() { char::from(*byte) } else { UNKNOWN }).collect()),
        _ => {
            let alphabet = ALPHABETS.iter().find(|alphabet| alphabet.page == page);
            alphabet
                .map(|alphabet| spelled(alphabet.high, bytes))
                .or_else(|| plain(page, bytes).then(|| spelled(PAGE_1252, bytes)))
        }
    }
}

fn plain(page: u32, bytes: &[u8]) -> bool {
    let shifted = SHIFTED.iter().find(|shifted| shifted.page == page);
    let unshifted = shifted.is_some_and(|shifted| !bytes.iter().any(|byte| shifted.shifts.contains(byte)));
    bytes.is_ascii() && (unshifted || ASCII_BELOW.contains(&page))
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

pub(crate) fn guessed(bytes: &[u8]) -> String {
    std::str::from_utf8(bytes).map_or_else(|_| western(bytes), str::to_owned)
}

pub(crate) fn western(bytes: &[u8]) -> String {
    spelled(PAGE_1252, bytes)
}

fn spelled(high: &str, bytes: &[u8]) -> String {
    let letters: Vec<char> = high.chars().collect();
    let above = |byte: u8| usize::from(byte).checked_sub(HIGH_FROM).and_then(|place| letters.get(place)).copied();
    bytes.iter().map(|byte| above(*byte).unwrap_or_else(|| char::from(*byte))).collect()
}
