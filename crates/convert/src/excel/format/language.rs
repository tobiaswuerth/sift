use sift_core::num::far;

const PARTED: char = '|';
const LANGUAGE_RADIX: u32 = 16;
const SHORTEST_CODE: usize = 3;
const REGION: u32 = 0xFFFF;
const TONGUE: u32 = 0x3FF;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct DateWords {
    tag: &'static str,
    code: u32,
    months: &'static str,
    short_months: &'static str,
    weekdays: &'static str,
    short_weekdays: &'static str,
}

const ENGLISH: DateWords = DateWords {
    tag: "en",
    code: 0x9,
    months: "January|February|March|April|May|June|July|August|September|October|November|December",
    short_months: "Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec",
    weekdays: "Sunday|Monday|Tuesday|Wednesday|Thursday|Friday|Saturday",
    short_weekdays: "Sun|Mon|Tue|Wed|Thu|Fri|Sat",
};
const LANGUAGES: &[DateWords] = &[
    DateWords {
        tag: "de-AT",
        code: 0xC07,
        months: "Jänner|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember",
        short_months: "Jän|Feb|Mär|Apr|Mai|Jun|Jul|Aug|Sep|Okt|Nov|Dez",
        weekdays: "Sonntag|Montag|Dienstag|Mittwoch|Donnerstag|Freitag|Samstag",
        short_weekdays: "So|Mo|Di|Mi|Do|Fr|Sa",
    },
    DateWords {
        tag: "nn-NO",
        code: 0x814,
        months: "januar|februar|mars|april|mai|juni|juli|august|september|oktober|november|desember",
        short_months: "jan.|feb.|mars|apr.|mai|juni|juli|aug.|sep.|okt.|nov.|des.",
        weekdays: "søndag|måndag|tysdag|onsdag|torsdag|fredag|laurdag",
        short_weekdays: "søn|mån|tys|ons|tor|fre|lau",
    },
    DateWords {
        tag: "de",
        code: 0x7,
        months: "Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember",
        short_months: "Jan|Feb|Mrz|Apr|Mai|Jun|Jul|Aug|Sep|Okt|Nov|Dez",
        weekdays: "Sonntag|Montag|Dienstag|Mittwoch|Donnerstag|Freitag|Samstag",
        short_weekdays: "So|Mo|Di|Mi|Do|Fr|Sa",
    },
    DateWords {
        tag: "fr",
        code: 0xC,
        months: "janvier|février|mars|avril|mai|juin|juillet|août|septembre|octobre|novembre|décembre",
        short_months: "janv.|févr.|mars|avr.|mai|juin|juil.|août|sept.|oct.|nov.|déc.",
        weekdays: "dimanche|lundi|mardi|mercredi|jeudi|vendredi|samedi",
        short_weekdays: "dim.|lun.|mar.|mer.|jeu.|ven.|sam.",
    },
    DateWords {
        tag: "it",
        code: 0x10,
        months: "gennaio|febbraio|marzo|aprile|maggio|giugno|luglio|agosto|settembre|ottobre|novembre|dicembre",
        short_months: "gen|feb|mar|apr|mag|giu|lug|ago|set|ott|nov|dic",
        weekdays: "domenica|lunedì|martedì|mercoledì|giovedì|venerdì|sabato",
        short_weekdays: "dom|lun|mar|mer|gio|ven|sab",
    },
    DateWords {
        tag: "es",
        code: 0xA,
        months: "enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|octubre|noviembre|diciembre",
        short_months: "ene.|feb.|mar.|abr.|may.|jun.|jul.|ago.|sep.|oct.|nov.|dic.",
        weekdays: "domingo|lunes|martes|miércoles|jueves|viernes|sábado",
        short_weekdays: "do.|lu.|ma.|mi.|ju.|vi.|sá.",
    },
    DateWords {
        tag: "pt",
        code: 0x16,
        months: "janeiro|fevereiro|março|abril|maio|junho|julho|agosto|setembro|outubro|novembro|dezembro",
        short_months: "jan|fev|mar|abr|mai|jun|jul|ago|set|out|nov|dez",
        weekdays: "domingo|segunda-feira|terça-feira|quarta-feira|quinta-feira|sexta-feira|sábado",
        short_weekdays: "dom|seg|ter|qua|qui|sex|sáb",
    },
    DateWords {
        tag: "nl",
        code: 0x13,
        months: "januari|februari|maart|april|mei|juni|juli|augustus|september|oktober|november|december",
        short_months: "jan|feb|mrt|apr|mei|jun|jul|aug|sep|okt|nov|dec",
        weekdays: "zondag|maandag|dinsdag|woensdag|donderdag|vrijdag|zaterdag",
        short_weekdays: "zo|ma|di|wo|do|vr|za",
    },
    DateWords {
        tag: "sv",
        code: 0x1D,
        months: "januari|februari|mars|april|maj|juni|juli|augusti|september|oktober|november|december",
        short_months: "jan|feb|mar|apr|maj|jun|jul|aug|sep|okt|nov|dec",
        weekdays: "söndag|måndag|tisdag|onsdag|torsdag|fredag|lördag",
        short_weekdays: "sön|mån|tis|ons|tor|fre|lör",
    },
    DateWords {
        tag: "da",
        code: 0x6,
        months: "januar|februar|marts|april|maj|juni|juli|august|september|oktober|november|december",
        short_months: "jan|feb|mar|apr|maj|jun|jul|aug|sep|okt|nov|dec",
        weekdays: "søndag|mandag|tirsdag|onsdag|torsdag|fredag|lørdag",
        short_weekdays: "sø|ma|ti|on|to|fr|lø",
    },
    DateWords {
        tag: "nb",
        code: 0x14,
        months: "januar|februar|mars|april|mai|juni|juli|august|september|oktober|november|desember",
        short_months: "jan|feb|mar|apr|mai|jun|jul|aug|sep|okt|nov|des",
        weekdays: "søndag|mandag|tirsdag|onsdag|torsdag|fredag|lørdag",
        short_weekdays: "søn.|man.|tir.|ons.|tor.|fre.|lør.",
    },
    DateWords {
        tag: "hu",
        code: 0xE,
        months: "január|február|március|április|május|június|július|augusztus|szeptember|október|november|december",
        short_months: "jan.|febr.|márc.|ápr.|máj.|jún.|júl.|aug.|szept.|okt.|nov.|dec.",
        weekdays: "vasárnap|hétfő|kedd|szerda|csütörtök|péntek|szombat",
        short_weekdays: "V|H|K|Sze|Cs|P|Szo",
    },
    DateWords {
        tag: "tr",
        code: 0x1F,
        months: "Ocak|Şubat|Mart|Nisan|Mayıs|Haziran|Temmuz|Ağustos|Eylül|Ekim|Kasım|Aralık",
        short_months: "Oca|Şub|Mar|Nis|May|Haz|Tem|Ağu|Eyl|Eki|Kas|Ara",
        weekdays: "Pazar|Pazartesi|Salı|Çarşamba|Perşembe|Cuma|Cumartesi",
        short_weekdays: "Paz|Pzt|Sal|Çar|Per|Cum|Cmt",
    },
    DateWords {
        tag: "ro",
        code: 0x18,
        months: "ianuarie|februarie|martie|aprilie|mai|iunie|iulie|august|septembrie|octombrie|noiembrie|decembrie",
        short_months: "ian.|feb.|mar.|apr.|mai|iun.|iul.|aug.|sept.|oct.|nov.|dec.",
        weekdays: "duminică|luni|marți|miercuri|joi|vineri|sâmbătă",
        short_weekdays: "dum.|lun.|mar.|mie.|joi|vin.|sâm.",
    },
];

impl DateWords {
    pub(super) const fn english() -> &'static Self {
        &ENGLISH
    }

    pub(super) fn named(written: &str) -> Option<&'static Self> {
        let name = written.split(',').next()?.trim();
        if name.len() < SHORTEST_CODE || !name.chars().all(|letter| letter.is_ascii_hexdigit()) {
            return tagged(name);
        }
        u32::from_str_radix(name, LANGUAGE_RADIX).map_or(None, numbered)
    }

    pub(super) fn month(&self, number: u64) -> &'static str {
        nth(self.months, number.saturating_sub(1))
    }

    pub(super) fn short_month(&self, number: u64) -> &'static str {
        nth(self.short_months, number.saturating_sub(1))
    }

    pub(super) fn weekday(&self, number: u64) -> &'static str {
        nth(self.weekdays, number)
    }

    pub(super) fn short_weekday(&self, number: u64) -> &'static str {
        nth(self.short_weekdays, number)
    }
}

fn numbered(code: u32) -> Option<&'static DateWords> {
    let region = code & REGION;
    let known = |own: u32| LANGUAGES.iter().find(|words| words.code == own);
    known(region).or_else(|| known(region & TONGUE))
}

fn tagged(name: &str) -> Option<&'static DateWords> {
    let known = |tag: &str| LANGUAGES.iter().find(|words| words.tag.eq_ignore_ascii_case(tag));
    known(name).or_else(|| known(name.split('-').next()?))
}

fn nth(names: &'static str, number: u64) -> &'static str {
    names.split(PARTED).nth(far(number)).unwrap_or_default()
}
