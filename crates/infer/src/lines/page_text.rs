use std::collections::BTreeMap;

use sift_core::page::{FOOTER_BEGIN, HEADER_END};

use crate::lines::described::described;
use crate::lines::formulas::{bare, with_dollars};
use crate::lines::reader_tables::{charted_table, marked_table};
use crate::lines::region_texts::{PageBounds, RegionText};
use crate::page_regions::{CORNER_NUMBERS, PageRegion};

const LEAST_HELD: f64 = 0.6;
const PART_BREAK: &str = "\n\n";
const PICTURE_PLACE: &str = "![]()";
const LINE_HYPHENS: [char; 3] = ['-', '\u{2010}', '\u{ad}'];
const LONGEST_NUMBER_PART: usize = 2;
const SECTION_LEVEL: usize = 2;
const DEEPEST_LEVEL: usize = 6;
const LEAST_DASHES: usize = 3;
const OPENING_MARKS: [&str; 4] = ["```", "~~~", "|", PICTURE_PLACE];
const PAGE_TITLE: &str = "doc_title";
const INLINE_FORMULA: &str = "inline_formula";
const READ_WHOLE: [&str; 3] = ["table", "chart", "display_formula"];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum WritingPart {
    Head,
    Body,
    Foot,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RegionForm {
    Plain,
    Title,
    Table,
    Chart,
    Formula,
    SetFormula,
    FormulaNumber,
    Picture,
    LeftOut,
}

struct RegionManner {
    label: &'static str,
    part: WritingPart,
    form: RegionForm,
}

const PLAIN_MANNER: RegionManner = RegionManner { label: "text", part: WritingPart::Body, form: RegionForm::Plain };
const MANNERS: [RegionManner; 14] = [
    RegionManner { label: "header", part: WritingPart::Head, form: RegionForm::Plain },
    RegionManner { label: "header_image", part: WritingPart::Head, form: RegionForm::Picture },
    RegionManner { label: "footer", part: WritingPart::Foot, form: RegionForm::Plain },
    RegionManner { label: "footer_image", part: WritingPart::Foot, form: RegionForm::Picture },
    RegionManner { label: "number", part: WritingPart::Body, form: RegionForm::LeftOut },
    RegionManner { label: PAGE_TITLE, part: WritingPart::Body, form: RegionForm::Title },
    RegionManner { label: "paragraph_title", part: WritingPart::Body, form: RegionForm::Title },
    RegionManner { label: "table", part: WritingPart::Body, form: RegionForm::Table },
    RegionManner { label: "chart", part: WritingPart::Body, form: RegionForm::Chart },
    RegionManner { label: "display_formula", part: WritingPart::Body, form: RegionForm::Formula },
    RegionManner { label: INLINE_FORMULA, part: WritingPart::Body, form: RegionForm::SetFormula },
    RegionManner { label: "formula_number", part: WritingPart::Body, form: RegionForm::FormulaNumber },
    RegionManner { label: "image", part: WritingPart::Body, form: RegionForm::Picture },
    RegionManner { label: "seal", part: WritingPart::Body, form: RegionForm::Picture },
];

fn manner(label: &str) -> &'static RegionManner {
    MANNERS.iter().find(|manner| manner.label == label).unwrap_or(&PLAIN_MANNER)
}

pub struct RegionSaid<'a> {
    pub label: &'a str,
    pub corners: [f32; CORNER_NUMBERS],
    pub text: &'a str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageWriting {
    pub text: String,
    pub pictures: Vec<usize>,
}

#[must_use]
pub fn standing(regions: Vec<PageRegion>, labels: &[String]) -> Vec<PageRegion> {
    let hidden = |place: usize, region: &PageRegion| {
        regions.iter().enumerate().filter(|(other, _)| *other != place).any(|(other, against)| {
            if region.corners.map(f32::to_bits) == against.corners.map(f32::to_bits) {
                return region.sure < against.sure || (region.sure <= against.sure && other < place);
            }
            let (own, around) = (region.label(labels), against.label(labels));
            let inline = own == INLINE_FORMULA && around != own && manner(around).form != RegionForm::Picture;
            (inline || (own == around && READ_WHOLE.contains(&own))) && held(&region.corners, &against.corners)
        })
    };
    let kept: Vec<bool> = regions.iter().enumerate().map(|(place, region)| !hidden(place, region)).collect();
    regions.into_iter().zip(kept).filter(|(_, kept)| *kept).map(|(region, _)| region).collect()
}

fn held(corners: &[f32; CORNER_NUMBERS], against: &[f32; CORNER_NUMBERS]) -> bool {
    let (own, around) = (PageBounds::of_corners(corners), PageBounds::of_corners(against));
    own.size() < around.size() && own.share_in(&around) >= LEAST_HELD
}

#[must_use]
pub fn every_region(regions: &[PageRegion], mut texts: Vec<RegionText>) -> Vec<RegionText> {
    let rank = |place: usize| regions.get(place).map(|region| region.rank);
    for place in 0..regions.len() {
        if texts.iter().any(|text| text.region == Some(place)) {
            continue;
        }
        let later = |text: &RegionText| text.region.is_some_and(|other| rank(other) > rank(place));
        let at = texts.iter().position(later).unwrap_or(texts.len());
        texts.insert(at, RegionText { region: Some(place), text: String::new() });
    }
    texts
}

fn worded(text: &str) -> bool {
    text.contains(char::is_alphanumeric)
}

fn literal(row: &str) -> String {
    let opened = row.trim();
    let titled = opened.trim_start_matches('#');
    let heading = titled.len() < opened.len() && (titled.is_empty() || titled.starts_with(char::is_whitespace));
    let dashes = opened.len() >= LEAST_DASHES && opened.trim_matches('-').is_empty();
    let marked = heading || dashes || OPENING_MARKS.iter().any(|mark| opened.starts_with(mark));
    if marked { format!("\\{opened}") } else { opened.to_owned() }
}

fn paragraph(text: &str) -> String {
    if !worded(text) {
        return String::new();
    }
    with_dollars(text.trim()).lines().map(literal).collect::<Vec<String>>().join("\n")
}

fn one_line(text: &str) -> String {
    let mut line = String::new();
    for row in text.lines().map(str::trim).filter(|row| !row.is_empty()) {
        let broken = line.strip_suffix(LINE_HYPHENS).is_some_and(|word| word.ends_with(char::is_alphanumeric));
        if broken && row.starts_with(char::is_lowercase) {
            line.pop();
        } else if !broken && !line.is_empty() {
            line.push(' ');
        }
        line.push_str(row);
    }
    line
}

fn section_level(title: &str) -> usize {
    let number = title.split_whitespace().next().unwrap_or_default().trim_end_matches(')');
    let counted =
        |part: &str| (1..=LONGEST_NUMBER_PART).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());
    let lettered = |part: &str| part.len() == 1 && part.bytes().all(|byte| byte.is_ascii_uppercase());
    let (first, further) = number.split_once('.').unwrap_or((number, ""));
    let deeper = further.split('.').filter(|part| !part.is_empty()).count();
    let numbered =
        (counted(first) || lettered(first)) && further.split('.').all(|part| part.is_empty() || counted(part));
    if numbered { SECTION_LEVEL.saturating_add(deeper).min(DEEPEST_LEVEL) } else { SECTION_LEVEL }
}

fn heading(region: &RegionSaid<'_>) -> String {
    let title = one_line(region.text);
    let level = if region.label == PAGE_TITLE { 1 } else { section_level(&title) };
    if worded(&title) { format!("{} {}", "#".repeat(level), with_dollars(&title)) } else { String::new() }
}

fn tabled(text: &str) -> String {
    marked_table(text).or_else(|| charted_table(text)).unwrap_or_else(|| paragraph(text))
}

fn unread(region: &RegionSaid<'_>) -> bool {
    let form = manner(region.label).form;
    let wordless = form == RegionForm::Chart && !worded(region.text);
    (form == RegionForm::Picture && described(region.text).is_none_or(|said| said.is_empty())) || wordless
}

fn pictured(region: &RegionSaid<'_>) -> String {
    if let Some(said) = described(region.text) {
        return if said.is_empty() { PICTURE_PLACE.to_owned() } else { said };
    }
    if !unread(region) {
        return tabled(region.text);
    }
    let below = paragraph(region.text);
    if below.is_empty() { PICTURE_PLACE.to_owned() } else { [PICTURE_PLACE, &below].join(PART_BREAK) }
}

struct SaidPage<'a> {
    regions: &'a [RegionSaid<'a>],
}

impl SaidPage<'_> {
    fn formula_beside(&self, place: usize, number: &RegionSaid<'_>) -> Option<usize> {
        let level = PageBounds::of_corners(&number.corners).level();
        let beside = |region: &RegionSaid<'_>| {
            let lying = PageBounds::of_corners(&region.corners);
            manner(region.label).form == RegionForm::Formula && !bare(region.text).is_empty() && lying.reaches(level)
        };
        let formulas = self.regions.iter().enumerate().filter(|(_, region)| beside(region)).map(|(other, _)| other);
        formulas.min_by_key(|other| other.abs_diff(place))
    }

    fn formula(&self, place: usize, formula: &str) -> String {
        let numbers = self.regions.iter().enumerate().filter(|(other, region)| {
            manner(region.label).form == RegionForm::FormulaNumber && self.formula_beside(*other, region) == Some(place)
        });
        let told: Vec<String> = numbers.map(|(_, region)| one_line(region.text)).filter(|told| worded(told)).collect();
        let written = bare(formula);
        if written.is_empty() || told.is_empty() {
            return if written.is_empty() { written } else { format!("$${written}$$") };
        }
        format!("$${written} \\tag*{{{}}}$$", told.join(", "))
    }

    fn set_formula(&self, region: &RegionSaid<'_>) -> String {
        let written = bare(region.text);
        let around = |other: &RegionSaid<'_>| {
            other.label != region.label && !other.text.is_empty() && held(&region.corners, &other.corners)
        };
        let again = written.is_empty() || self.regions.iter().any(around);
        if again { String::new() } else { format!("${written}$") }
    }

    fn formula_number(&self, place: usize, region: &RegionSaid<'_>) -> String {
        if self.formula_beside(place, region).is_some() { String::new() } else { paragraph(region.text) }
    }

    fn block(&self, place: usize, region: &RegionSaid<'_>) -> String {
        match manner(region.label).form {
            RegionForm::Plain => paragraph(region.text),
            RegionForm::Title => heading(region),
            RegionForm::Table => tabled(region.text),
            RegionForm::Chart | RegionForm::Picture => pictured(region),
            RegionForm::Formula => self.formula(place, region.text),
            RegionForm::SetFormula => self.set_formula(region),
            RegionForm::FormulaNumber => self.formula_number(place, region),
            RegionForm::LeftOut => String::new(),
        }
    }
}

#[must_use]
pub fn page_text(regions: &[RegionSaid<'_>]) -> PageWriting {
    let page = SaidPage { regions };
    let mut order: Vec<(usize, &RegionSaid<'_>)> = regions.iter().enumerate().collect();
    order.sort_by_key(|(_, region)| manner(region.label).part);
    let mut pictures = Vec::new();
    let mut parts: BTreeMap<WritingPart, Vec<String>> = BTreeMap::new();
    for (place, region) in order {
        let block = page.block(place, region).replace([HEADER_END, FOOTER_BEGIN], "");
        if block.is_empty() {
            continue;
        }
        if unread(region) {
            pictures.push(place);
        }
        parts.entry(manner(region.label).part).or_default().push(block);
    }
    let mut part = |part: WritingPart| parts.remove(&part).map(|blocks| blocks.join(PART_BREAK));
    let header = part(WritingPart::Head).map(|header| format!("{header}{HEADER_END}"));
    let body = part(WritingPart::Body);
    let footer = part(WritingPart::Foot).map(|footer| format!("{FOOTER_BEGIN}{footer}"));
    PageWriting { text: [header, body, footer].into_iter().flatten().collect(), pictures }
}
