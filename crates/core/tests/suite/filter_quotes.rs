use sift_core::filter::{Filter, Op, Operand, filter};

fn is(key: &str, value: Operand) -> Filter {
    Filter::Test { key: key.to_owned(), op: Op::Is, value }
}

fn quoted(value: &str) -> Filter {
    is("title", Operand::Quoted(value.to_owned()))
}

fn bare(value: &str) -> Filter {
    is("title", Operand::Written(value.to_owned()))
}

fn refused(text: &str) -> Option<String> {
    filter(text).err().map(|refused| refused.0)
}

#[test]
fn an_apostrophe_inside_a_bare_word_is_no_quote() {
    assert_eq!(filter("title = don't"), Ok(bare("don't")));
    assert_eq!(filter("title = don\u{2019}t"), Ok(bare("don't")));
    assert_eq!(filter("title = dogs'"), Ok(bare("dogs'")));
    assert_eq!(filter("author's"), Ok(Filter::Has("author's".to_owned())));
    assert_eq!(filter("title='don''t'"), Ok(quoted("don't")));
    assert_eq!(refused("title = 'dogs"), Some("a quote is not closed".to_owned()));
}

#[test]
fn typographic_quotes_quote_a_value_and_a_name() {
    let pairs = [
        "\u{201c}a note\u{201d}",
        "\u{201e}a note\u{201c}",
        "\u{201e}a note\u{201d}",
        "\u{201d}a note\u{201d}",
        "\u{2018}a note\u{2019}",
        "\u{201a}a note\u{2018}",
        "\u{ab}a note\u{bb}",
        "\u{ab}\u{202f}a note\u{202f}\u{bb}",
        "\u{bb}a note\u{ab}",
    ];
    for text in pairs {
        assert_eq!(filter(&format!("title = {text}")), Ok(quoted("a note")), "{text}");
        let named = filter(&format!("{} = 3", text.replace('\u{202f}', "")));
        assert_eq!(named, Ok(is("a note", Operand::Written("3".to_owned()))), "{text}");
    }
    assert_eq!(filter("title = \u{201c}say \u{201d}\u{201d}hi\u{201d}"), Ok(quoted("say \u{201d}hi")));
    assert_eq!(refused("title = \u{201c}note"), Some("a quote is not closed".to_owned()));
}

#[test]
fn a_mark_that_cannot_be_seen_is_no_part_of_a_filter() {
    assert_eq!(filter("a \u{200b}and b"), filter("a and b"));
    assert_eq!(filter("a a\u{200b}nd b"), filter("a and b"));
    assert_eq!(filter("title !\u{200b}= x"), filter("title != x"));
    assert_eq!(filter("title = \u{200b}\"x\""), Ok(quoted("x")));
    assert_eq!(filter("\u{feff}title = x"), Ok(bare("x")));
    assert_eq!(refused("title = \u{200b}"), Some("`title =` lacks a value".to_owned()));
    assert_eq!(refused("title != \u{200b}"), Some("`title !=` lacks a value".to_owned()));
    assert_eq!(refused("a b\u{200b}c"), Some("`bc` was not expected".to_owned()));
    assert_eq!(refused("\"\u{200b}\" = 3"), Some("\"\" cannot start a test: name a field".to_owned()));
}

#[test]
fn a_number_too_large_is_refused_however_its_digits_are_written() {
    for value in ["\u{ff11}\u{ff45}\u{ff19}\u{ff19}\u{ff19}", "1e9\u{200b}99", "1E999\u{200b}"] {
        let why = refused(&format!("year < {value}"));
        assert!(why.is_some_and(|why| why.ends_with("is no number sift can compare")), "{value:?}");
    }
}
