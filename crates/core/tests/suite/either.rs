use sift_core::query::{Refused, parsed};

type Texts = Vec<Vec<String>>;

fn texts(joined: &str) -> Texts {
    joined.split('|').filter(|text| !text.is_empty()).map(words).collect()
}

fn words(text: &str) -> Vec<String> {
    text.split(' ').map(str::to_owned).collect()
}

#[derive(Debug, PartialEq, Eq)]
struct Required {
    all: Texts,
    either: Vec<Texts>,
}

fn required(query: &str) -> Result<Required, Refused> {
    parsed(query).map(|query| Required { all: query.phrases, either: query.either })
}

fn expected(all: &str, either: &[&str]) -> Required {
    Required { all: texts(all), either: either.iter().map(|sides| texts(sides)).collect() }
}

#[test]
fn or_joins_the_words_and_quoted_texts_beside_it_where_one_of_them_is_quoted() {
    assert_eq!(required("\"red fox\" OR \"blue fox\""), Ok(expected("", &["red fox|blue fox"])));
    assert_eq!(required("den \"a b\" \"c d\" OR \"e f\" OR g h"), Ok(expected("a b", &["c d|e f|g"])));
    assert_eq!(required("fox OR \"a b\" \"c d\""), Ok(expected("c d", &["fox|a b"])));
    assert_eq!(required("\"a b\" OR \"c d\" \"e f\" OR \"g h\""), Ok(expected("", &["a b|c d", "e f|g h"])));
    assert_eq!(required("fox OR hen OR den"), Ok(expected("", &[])));
}

#[test]
fn an_or_that_has_no_word_or_quoted_text_on_both_sides_is_read_as_nothing() {
    for query in ["OR \"a b\"", "\"a b\" OR", "\"a b\" OR pre*", "\"a b\" OR -c", "\"a b\" OR AND c", "\"a b\" or c"] {
        assert_eq!(required(query), Ok(expected("a b", &[])), "{query}");
    }
    assert_eq!(required("\"a b\" AND \"c d\""), Ok(expected("a b|c d", &[])));
    assert_eq!(required("\"a b\" OR -\"c d\"").err(), Some(Refused::Left("-\"c d\"".to_owned())));
}

#[test]
fn texts_joined_by_or_are_held_once_and_a_text_joined_with_itself_stands_alone() {
    assert_eq!(required("\"a b\" OR \"a b\""), Ok(expected("a b", &[])));
    assert_eq!(required("\"a b\" OR c \"a b\" OR c"), Ok(expected("", &["a b|c"])));
}

#[test]
fn texts_joined_by_or_are_applied_whole_or_not_at_all_within_the_64_quoted_words() -> Result<(), Refused> {
    let row = |count: usize| vec!["a"; count].join(" ");
    let fits = parsed(&format!("\"{}\" OR \"b c\"", row(62)))?;
    assert_eq!((fits.either.len(), fits.quotes_cut), (1, false));
    let long = parsed(&format!("\"{}\" OR \"b c\"", row(63)))?;
    assert_eq!((long.either.len(), long.phrases.len(), long.quotes_cut), (0, 0, true));
    let after = parsed(&format!("\"{}\" OR \"b c\" \"d e\"", row(62)))?;
    assert_eq!((after.either.len(), after.phrases.len(), after.quotes_cut), (1, 0, true));
    let many: Vec<String> = (0..64).map(|number| format!("w{number}")).collect();
    let behind = parsed(&format!("\"w0 w1\" OR \"x y\" {} \"w0 w1\" OR \"w0 y\"", many.join(" ")))?;
    assert_eq!((behind.either.len(), behind.phrases_behind, behind.cut), (1, 1, true));
    Ok(())
}
