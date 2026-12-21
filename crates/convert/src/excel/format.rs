use super::code;
use super::date::{self, Epoch};

enum Digit {
    Zero,
    Hash,
    Question,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExponentSign {
    Plus,
    Leave,
}

enum NumberPart {
    Text(String),
    Place(Digit),
    Dot,
    Comma,
    Percent,
    At,
    Exponent { sign: ExponentSign },
}

struct Pattern {
    integer_places: usize,
    integer_zeros: usize,
    decimal_places: usize,
    decimal_zeros: usize,
    grouping: bool,
    scaling: usize,
    exponent: Option<ExponentSign>,
    exponent_places: usize,
}

struct PatternState {
    decimal: bool,
    exponent: bool,
    last_integer: Option<usize>,
    last_place: Option<usize>,
}

struct PickedSection<'a> {
    section: &'a str,
    prefix: &'static str,
}

struct NumberText {
    integer: String,
    fraction: String,
    exponent: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RenderStage {
    Start,
    Integer,
    Decimal,
    Exponent,
}

struct RenderState {
    stage: RenderStage,
}

pub(crate) fn shown(code: &str, value: f64, epoch: Epoch) -> String {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("general") {
        return general(value);
    }
    let sections: Vec<&str> = code.split(';').collect();
    let choice = choose(&sections, value);
    let section = choice.section.trim();
    if section.is_empty() {
        return String::new();
    }
    let magnitude = value.abs();
    let body = if section.eq_ignore_ascii_case("general") {
        general(magnitude)
    } else if date::is_date(section) {
        date::render(section, magnitude, epoch)
    } else {
        render_number(&tokenize(section), magnitude)
    };
    if body.is_empty() {
        return String::new();
    }
    let mut shown = String::from(choice.prefix);
    shown.push_str(&body);
    shown
}

fn choose<'a>(sections: &'a [&'a str], value: f64) -> PickedSection<'a> {
    if value < 0.0 {
        if let Some(second) = sections.get(1) {
            return PickedSection { section: second, prefix: "" };
        }
        return PickedSection { section: sections.first().copied().unwrap_or(""), prefix: "-" };
    }
    if value == 0.0 {
        if let Some(third) = sections.get(2) {
            return PickedSection { section: third, prefix: "" };
        }
        return PickedSection { section: sections.first().copied().unwrap_or(""), prefix: "" };
    }
    PickedSection { section: sections.first().copied().unwrap_or(""), prefix: "" }
}

fn general(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.fract() == 0.0 && value.abs() < 1_000_000_000_000_000.0 {
        return format!("{value:.0}");
    }
    format!("{value}")
}

fn tokenize(section: &str) -> Vec<NumberPart> {
    let chars = code::chars(section);
    let mut tokens = Vec::with_capacity(chars.len());
    let mut cursor = 0_usize;
    while let Some(letter) = code::at(&chars, cursor) {
        cursor = next_token(&chars, cursor, letter, &mut tokens);
    }
    tokens
}

fn next_token(chars: &[char], index: usize, letter: char, tokens: &mut Vec<NumberPart>) -> usize {
    match letter {
        '[' => bracket_token(chars, index, tokens),
        '0' | '#' | '?' => digit_token(letter, index, tokens),
        '.' | ',' | '%' | '@' => mark_token(letter, index, tokens),
        '"' | '\\' => {
            let scanned = code::text_literal(chars, index, letter);
            tokens.push(NumberPart::Text(scanned.text));
            scanned.next
        }
        '_' | '*' => skipped_token(chars, index, letter, tokens),
        'E' | 'e' => exponent_token(chars, index, letter, tokens),
        other => literal(index, &other.to_string(), tokens),
    }
}

fn skipped_token(chars: &[char], index: usize, letter: char, tokens: &mut Vec<NumberPart>) -> usize {
    if letter == '_' {
        tokens.push(NumberPart::Text(" ".to_owned()));
    }
    code::skip_one(chars, index)
}

fn digit_token(letter: char, index: usize, tokens: &mut Vec<NumberPart>) -> usize {
    let digit = match letter {
        '0' => Digit::Zero,
        '#' => Digit::Hash,
        _ => Digit::Question,
    };
    tokens.push(NumberPart::Place(digit));
    index.saturating_add(1)
}

fn mark_token(letter: char, index: usize, tokens: &mut Vec<NumberPart>) -> usize {
    let part = match letter {
        '.' => NumberPart::Dot,
        ',' => NumberPart::Comma,
        '%' => NumberPart::Percent,
        _ => NumberPart::At,
    };
    tokens.push(part);
    index.saturating_add(1)
}

fn literal(index: usize, text: &str, tokens: &mut Vec<NumberPart>) -> usize {
    tokens.push(NumberPart::Text(text.to_owned()));
    index.saturating_add(1)
}

fn exponent_token(chars: &[char], index: usize, letter: char, tokens: &mut Vec<NumberPart>) -> usize {
    let sign_at = index.saturating_add(1);
    if let Some(sign) = code::at(chars, sign_at)
        && matches!(sign, '+' | '-')
    {
        let plus = if sign == '+' { ExponentSign::Plus } else { ExponentSign::Leave };
        tokens.push(NumberPart::Exponent { sign: plus });
        return sign_at.saturating_add(1);
    }
    literal(index, &letter.to_string(), tokens)
}

fn bracket_token(chars: &[char], index: usize, tokens: &mut Vec<NumberPart>) -> usize {
    let scanned = code::bracketed(chars, index);
    if let Some(symbol) = code::currency(&scanned.text) {
        tokens.push(NumberPart::Text(symbol.to_owned()));
    }
    scanned.next
}

fn pattern(tokens: &[NumberPart]) -> Pattern {
    let mut shape = Pattern {
        integer_places: 0,
        integer_zeros: 0,
        decimal_places: 0,
        decimal_zeros: 0,
        grouping: false,
        scaling: 0,
        exponent: None,
        exponent_places: 0,
    };
    let mut state = PatternState { decimal: false, exponent: false, last_integer: None, last_place: None };
    for (index, token) in tokens.iter().enumerate() {
        match token {
            NumberPart::Dot => state.decimal = true,
            NumberPart::Exponent { sign } => begin_exponent(&mut shape, &mut state, *sign),
            NumberPart::Place(place) => place_token(&mut shape, &mut state, place, index),
            NumberPart::Text(_) | NumberPart::Comma | NumberPart::Percent | NumberPart::At => {}
        }
    }
    commas(tokens, &mut shape, &state);
    shape
}

const fn begin_exponent(shape: &mut Pattern, state: &mut PatternState, sign: ExponentSign) {
    shape.exponent = Some(sign);
    state.exponent = true;
}

const fn place_token(shape: &mut Pattern, state: &mut PatternState, place: &Digit, index: usize) {
    if state.exponent {
        shape.exponent_places = shape.exponent_places.saturating_add(1);
        return;
    }
    if state.decimal {
        shape.decimal_places = shape.decimal_places.saturating_add(1);
        if matches!(place, Digit::Zero) {
            shape.decimal_zeros = shape.decimal_zeros.saturating_add(1);
        }
        state.last_place = Some(index);
        return;
    }
    shape.integer_places = shape.integer_places.saturating_add(1);
    if matches!(place, Digit::Zero) {
        shape.integer_zeros = shape.integer_zeros.saturating_add(1);
    }
    state.last_integer = Some(index);
    state.last_place = Some(index);
}

fn commas(tokens: &[NumberPart], shape: &mut Pattern, state: &PatternState) {
    for (index, token) in tokens.iter().enumerate() {
        if !matches!(token, NumberPart::Comma) {
            continue;
        }
        if state.last_integer.is_some_and(|last| index < last) {
            shape.grouping = true;
        } else if state.last_place.is_some_and(|last| index > last) {
            shape.scaling = shape.scaling.saturating_add(1);
        }
    }
}

fn render_number(tokens: &[NumberPart], value: f64) -> String {
    let shape = pattern(tokens);
    let mut scaled = value;
    for token in tokens {
        if matches!(token, NumberPart::Percent) {
            scaled *= 100.0;
        }
    }
    for _ in 0..shape.scaling {
        scaled /= 1_000.0;
    }
    let written = written(&shape, scaled);
    render_tokens(tokens, &written)
}

fn render_tokens(tokens: &[NumberPart], written: &NumberText) -> String {
    let mut state = RenderState { stage: RenderStage::Start };
    let mut out = String::new();
    for token in tokens {
        match token {
            NumberPart::Text(text) => out.push_str(text),
            NumberPart::Percent => out.push('%'),
            NumberPart::Place(_) => place_part(written, &mut state, &mut out),
            NumberPart::Dot => decimal_part(written, &mut state, &mut out),
            NumberPart::Exponent { .. } => exponent_part(written, &mut state, &mut out),
            NumberPart::Comma | NumberPart::At => {}
        }
    }
    out
}

fn place_part(written: &NumberText, state: &mut RenderState, out: &mut String) {
    if state.stage == RenderStage::Start {
        out.push_str(&written.integer);
        state.stage = RenderStage::Integer;
    }
}

fn decimal_part(written: &NumberText, state: &mut RenderState, out: &mut String) {
    if matches!(state.stage, RenderStage::Start | RenderStage::Integer) {
        state.stage = RenderStage::Decimal;
        out.push('.');
        out.push_str(&written.fraction);
    }
}

fn exponent_part(written: &NumberText, state: &mut RenderState, out: &mut String) {
    if state.stage != RenderStage::Exponent {
        state.stage = RenderStage::Exponent;
        out.push('E');
        out.push_str(&written.exponent);
    }
}

fn written(shape: &Pattern, value: f64) -> NumberText {
    shape.exponent.map_or_else(|| plain_written(shape, value), |sign| exponent_written(shape, value, sign))
}

fn exponent_written(shape: &Pattern, value: f64, sign: ExponentSign) -> NumberText {
    let raw = format!("{:.*e}", shape.decimal_places, value);
    let (mantissa, exponent_text) = raw.split_once('e').unwrap_or((raw.as_str(), "0"));
    let magnitude = exponent_text.parse::<i32>().unwrap_or(0).unsigned_abs();
    let mut digits = magnitude.to_string();
    let width = shape.exponent_places.max(1);
    while digits.len() < width {
        digits.insert(0, '0');
    }
    let marker = if exponent_text.starts_with('-') {
        "-"
    } else if sign == ExponentSign::Plus {
        "+"
    } else {
        ""
    };
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    NumberText {
        integer: shaped_integer(shape, integer),
        fraction: shaped_fraction(shape, fraction),
        exponent: format!("{marker}{digits}"),
    }
}

fn plain_written(shape: &Pattern, value: f64) -> NumberText {
    let raw = format!("{:.*}", shape.decimal_places, value);
    let (integer, fraction) = raw.split_once('.').unwrap_or((raw.as_str(), ""));
    NumberText {
        integer: shaped_integer(shape, integer),
        fraction: shaped_fraction(shape, fraction),
        exponent: String::new(),
    }
}

fn shaped_integer(shape: &Pattern, raw: &str) -> String {
    let mut digits = raw.to_owned();
    let blank = shape.integer_places == 0 || (digits == "0" && shape.integer_zeros == 0 && shape.integer_places > 0);
    if blank {
        digits.clear();
    }
    while digits.len() < shape.integer_zeros {
        digits.insert(0, '0');
    }
    if shape.grouping && !digits.is_empty() { grouped(&digits) } else { digits }
}

fn shaped_fraction(shape: &Pattern, raw: &str) -> String {
    let mut digits = raw.to_owned();
    while digits.len() > shape.decimal_zeros && digits.ends_with('0') {
        digits.truncate(digits.len().saturating_sub(1));
    }
    digits
}

fn grouped(digits: &str) -> String {
    let mut reversed = String::new();
    for (index, letter) in digits.chars().rev().enumerate() {
        if index.checked_rem(3) == Some(0) && index > 0 {
            reversed.push(',');
        }
        reversed.push(letter);
    }
    reversed.chars().rev().collect()
}
