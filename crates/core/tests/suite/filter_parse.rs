use sift_core::filter::{Filter, Op, Operand, Unfiltered, filter};

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn test(key: &str, op: Op, value: &str) -> Filter {
    Filter::Test { key: key.to_owned(), op, value: Operand::Written(value.to_owned()) }
}

fn quoted(key: &str, op: Op, value: &str) -> Filter {
    Filter::Test { key: key.to_owned(), op, value: Operand::Quoted(value.to_owned()) }
}

fn refused(text: &str) -> Result<String, Box<dyn std::error::Error>> {
    match filter(text) {
        Err(Unfiltered(why)) => Ok(why),
        Ok(parsed) => Err(format!("{text:?} was read as {parsed:?}").into()),
    }
}

#[test]
fn each_comparison_operator_makes_its_test() -> Outcome {
    assert_eq!(filter("year = 2024")?, test("year", Op::Is, "2024"));
    assert_eq!(filter("year<2024")?, test("year", Op::Below, "2024"));
    assert_eq!(filter("year <= 2024")?, test("year", Op::AtMost, "2024"));
    assert_eq!(filter("year>2024")?, test("year", Op::Above, "2024"));
    assert_eq!(filter("year >=2024")?, test("year", Op::AtLeast, "2024"));
    Ok(())
}

#[test]
fn not_equal_is_the_negation_of_equal() -> Outcome {
    let expected = Filter::Not(Box::new(test("type", Op::Is, "note")));
    assert_eq!(filter("type != note")?, expected);
    assert_eq!(filter("type!=note")?, expected);
    Ok(())
}

#[test]
fn a_bare_field_name_tests_for_presence() -> Outcome {
    assert_eq!(filter("author")?, Filter::Has("author".to_owned()));
    Ok(())
}

#[test]
fn quoted_values_may_hold_spaces_and_operators() -> Outcome {
    assert_eq!(filter("title = \"a b = c (d)\"")?, quoted("title", Op::Is, "a b = c (d)"));
    assert_eq!(filter("title = \"\"")?, quoted("title", Op::Is, ""));
    Ok(())
}

#[test]
fn values_are_folded_and_trimmed() -> Outcome {
    assert_eq!(filter("city = Zürich")?, test("city", Op::Is, "zurich"));
    assert_eq!(filter("city = \"  CAFÉ \"")?, quoted("city", Op::Is, "cafe"));
    assert_eq!(filter("type = \"\u{200b} note \u{200b}\"")?, quoted("type", Op::Is, "note"));
    assert_eq!(filter("type = \u{200b}note")?, test("type", Op::Is, "note"));
    Ok(())
}

#[test]
fn keys_keep_their_case() -> Outcome {
    assert_eq!(filter("Year = 1")?, test("Year", Op::Is, "1"));
    Ok(())
}

#[test]
fn and_binds_tighter_than_or() -> Outcome {
    let and_first = Filter::Any(vec![
        Filter::All(vec![Filter::Has("a".to_owned()), Filter::Has("b".to_owned())]),
        Filter::Has("c".to_owned()),
    ]);
    assert_eq!(filter("a and b or c")?, and_first);
    let and_last = Filter::Any(vec![
        Filter::Has("a".to_owned()),
        Filter::All(vec![Filter::Has("b".to_owned()), Filter::Has("c".to_owned())]),
    ]);
    assert_eq!(filter("a or b and c")?, and_last);
    Ok(())
}

#[test]
fn parentheses_group() -> Outcome {
    let expected = Filter::All(vec![
        Filter::Any(vec![Filter::Has("a".to_owned()), Filter::Has("b".to_owned())]),
        Filter::Has("c".to_owned()),
    ]);
    assert_eq!(filter("(a or b) and c")?, expected);
    assert_eq!(filter("((a))")?, Filter::Has("a".to_owned()));
    Ok(())
}

#[test]
fn the_keywords_are_read_in_any_case() -> Outcome {
    let expected = Filter::Any(vec![
        Filter::All(vec![Filter::Has("a".to_owned()), Filter::Not(Box::new(Filter::Has("b".to_owned())))]),
        Filter::Has("c".to_owned()),
    ]);
    assert_eq!(filter("a AND Not b Or c")?, expected);
    assert_eq!(filter("a and not b or c")?, expected);
    Ok(())
}

#[test]
fn not_applies_to_the_next_test_or_group_and_nests() -> Outcome {
    let inner = Filter::Has("a".to_owned());
    assert_eq!(filter("not not a")?, Filter::Not(Box::new(Filter::Not(Box::new(inner)))));
    let group = Filter::Any(vec![Filter::Has("a".to_owned()), Filter::Has("b".to_owned())]);
    assert_eq!(filter("not (a or b)")?, Filter::Not(Box::new(group)));
    Ok(())
}

#[test]
fn a_quoted_keyword_is_a_value_not_an_operator() -> Outcome {
    assert_eq!(filter("kind = \"and\"")?, quoted("kind", Op::Is, "and"));
    Ok(())
}

#[test]
fn marked_asks_for_text_a_model_read_and_not_marked_excludes_it() -> Outcome {
    assert_eq!(filter("marked")?, Filter::Marked);
    assert_eq!(filter("MARKED")?, Filter::Marked);
    assert_eq!(filter("not marked")?, Filter::Not(Box::new(Filter::Marked)));
    assert_eq!(
        filter("year >= 2024 and marked")?,
        Filter::All(vec![test("year", Op::AtLeast, "2024"), Filter::Marked])
    );
    assert_eq!(filter("marked or type = note")?, Filter::Any(vec![Filter::Marked, test("type", Op::Is, "note")]));
    assert_eq!(refused("marked = 1")?, "`=` was not expected");
    Ok(())
}

#[test]
fn an_unclosed_quote_is_refused() -> Outcome {
    assert_eq!(refused("title = \"abc")?, "a quote is not closed");
    Ok(())
}

#[test]
fn a_lone_exclamation_mark_is_refused() -> Outcome {
    assert_eq!(refused("a ! b")?, "`!` is no operator: write =, !=, <, <=, > or >=");
    assert_eq!(refused("a !")?, "`!` is no operator: write =, !=, <, <=, > or >=");
    Ok(())
}

#[test]
fn an_operator_without_a_value_is_refused_naming_the_field() -> Outcome {
    assert_eq!(refused("year >=")?, "`year >=` lacks a value");
    assert_eq!(refused("(year <)")?, "`year <` lacks a value");
    Ok(())
}

#[test]
fn a_stray_token_is_refused_naming_it() -> Outcome {
    assert_eq!(refused("a b")?, "`b` was not expected");
    assert_eq!(refused("a )")?, "`)` was not expected");
    assert_eq!(refused("a = 1 \"x\"")?, "\"x\" was not expected");
    assert_eq!(refused("a (b)")?, "`(` was not expected");
    Ok(())
}

#[test]
fn a_token_that_cannot_start_a_test_is_refused() -> Outcome {
    assert_eq!(refused("= 3")?, "`=` cannot start a test: name a field");
    assert_eq!(refused("\"\" = 3")?, "\"\" cannot start a test: name a field");
    assert_eq!(refused("' ' = 3")?, "\" \" cannot start a test: name a field");
    assert_eq!(refused(")")?, "`)` cannot start a test: name a field");
    Ok(())
}

#[test]
fn an_unclosed_parenthesis_is_refused() -> Outcome {
    assert_eq!(refused("(a or b")?, "a parenthesis is not closed");
    assert_eq!(refused("(")?, "it ends where a test was expected");
    Ok(())
}

#[test]
fn empty_text_and_a_dangling_keyword_are_refused() -> Outcome {
    assert_eq!(refused("")?, "it ends where a test was expected");
    assert_eq!(refused("   ")?, "it ends where a test was expected");
    assert_eq!(refused("a and")?, "it ends where a test was expected");
    assert_eq!(refused("or a")?, "`or` cannot start a test: name a field");
    assert_eq!(refused("AND x = 1")?, "`AND` cannot start a test: name a field");
    Ok(())
}

#[test]
fn a_refusal_reads_as_advice() -> Outcome {
    let Err(error) = filter("a b") else { return Err("a b was accepted".into()) };
    let shown = error.to_string();
    assert!(shown.starts_with("the filter cannot be read: `b` was not expected"), "{shown}");
    assert!(shown.contains("year >= 2024"), "{shown}");
    Ok(())
}

#[test]
fn a_filter_of_thirty_two_tests_is_read_and_one_of_thirty_three_is_refused() -> Outcome {
    let tests =
        |count: usize| (0..count).map(|number| format!("f{number} = {number}")).collect::<Vec<_>>().join(" or ");
    let all_tests = (0..32).map(|number| test(&format!("f{number}"), Op::Is, &number.to_string())).collect();
    assert_eq!(filter(&tests(32))?, Filter::Any(all_tests));
    assert_eq!(refused(&tests(33))?, "it holds more than 32 tests");
    Ok(())
}

#[test]
fn a_filter_nested_sixteen_deep_is_read_and_seventeen_deep_is_refused() -> Outcome {
    let nested = |depth: usize| format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
    let negated = |depth: usize| format!("{}x", "not ".repeat(depth));
    let deepest = (0..16).fold(Filter::Has("x".to_owned()), |inner, _| Filter::Not(Box::new(inner)));
    assert_eq!(filter(&nested(16))?, Filter::Has("x".to_owned()));
    assert_eq!(filter(&negated(16))?, deepest);
    assert_eq!(refused(&nested(17))?, "it nests more than 16 levels deep");
    assert_eq!(refused(&negated(17))?, "it nests more than 16 levels deep");
    assert_eq!(refused(&nested(5000))?, "it nests more than 16 levels deep");
    Ok(())
}

#[test]
fn a_filter_of_a_hundred_tests_is_refused_and_a_short_one_is_not() -> Outcome {
    let join = |count: usize| (0..count).map(|number| format!("f{number}")).collect::<Vec<_>>().join(" or ");
    let fields = (0..10).map(|number| Filter::Has(format!("f{number}"))).collect();
    assert_eq!(filter(&join(10))?, Filter::Any(fields));
    assert_eq!(refused(&join(100))?, "it holds more than 32 tests");
    Ok(())
}

#[test]
fn single_quotes_quote_a_value_as_double_ones_do() -> Outcome {
    assert_eq!(filter("tags = 'machine learning'"), filter("tags = \"machine learning\""));
    assert_eq!(refused("tags = 'ml")?, "a quote is not closed");
    Ok(())
}

#[test]
fn an_operator_that_is_not_one_is_named_with_the_ones_there_are() -> Outcome {
    let told = |written: &str| format!("`{written}` is no operator: write =, !=, <, <=, > or >=");
    assert_eq!(refused("year == 2020")?, told("=="));
    assert_eq!(refused("year <> 2020")?, told("<>"));
    assert_eq!(refused("year => 2020")?, told("=>"));
    assert_eq!(refused("year ! 2020")?, told("!"));
    assert_eq!(filter("year!=-5")?, Filter::Not(Box::new(test("year", Op::Is, "-5"))));
    Ok(())
}

#[test]
fn a_quoted_value_is_kept_as_written_and_a_mark_written_twice_is_the_mark() -> Outcome {
    assert_eq!(filter("title = \"release*\"")?, quoted("title", Op::Is, "release*"));
    assert_eq!(filter("title = release*")?, test("title", Op::Is, "release*"));
    assert_eq!(filter("title = \"say \"\"hi\"\"\"")?, quoted("title", Op::Is, "say \"hi\""));
    let both = Filter::All(vec![quoted("title", Op::Is, "it's"), test("year", Op::Above, "2000")]);
    assert_eq!(filter("title = 'it''s' and year > 2000")?, both);
    assert_eq!(filter("title >= '2024'")?, quoted("title", Op::AtLeast, "2024"));
    assert_eq!(refused("title = 'it''s")?, "a quote is not closed");
    Ok(())
}

#[test]
fn a_field_name_in_quotes_may_hold_what_would_end_a_word_and_is_no_keyword() -> Outcome {
    assert_eq!(filter("\"date created\" > 2024")?, test("date created", Op::Above, "2024"));
    assert_eq!(filter("'size (kb) >= \"x\"' = 3")?, test("size (kb) >= \"x\"", Op::Is, "3"));
    assert_eq!(filter("\"Author's note\"")?, Filter::Has("Author's note".to_owned()));
    let named = ["and", "or", "not", "marked"].map(|word| filter(&format!("\"{word}\"")));
    assert_eq!(named, ["and", "or", "not", "marked"].map(|word| Ok(Filter::Has(word.to_owned()))));
    let last = Filter::Not(Box::new(test("c d", Op::Below, "1")));
    assert_eq!(filter("(\"a b\" and not \"c d\" < 1)")?, Filter::All(vec![Filter::Has("a b".to_owned()), last]));
    Ok(())
}

#[test]
fn tests_of_names_in_quotes_count_as_tests() -> Outcome {
    let many = |count: usize| vec!["\"a b\" = 1"; count].join(" or ");
    assert_eq!(refused(&many(33))?, "it holds more than 32 tests");
    assert_eq!(refused(&vec!["marked"; 33].join(" or "))?, "it holds more than 32 tests");
    assert_eq!(filter(&many(32))?, Filter::Any(vec![test("a b", Op::Is, "1"); 32]));
    Ok(())
}

#[test]
fn a_number_too_large_to_compare_is_refused_and_one_in_quotes_is_text() -> Outcome {
    for value in ["1e999", "-1e999"] {
        let why = refused(&format!("year < {value}"))?;
        assert!(why.contains(&format!("`{value}` is no number sift can compare")), "{why}");
    }
    let whole = "9".repeat(400);
    for value in ["1e308", whole.as_str()] {
        assert_eq!(filter(&format!("year < {value}"))?, test("year", Op::Below, value));
    }
    assert_eq!(filter("year = '1e999'")?, quoted("year", Op::Is, "1e999"));
    Ok(())
}

#[test]
fn a_refusal_repeats_only_the_beginning_of_a_long_part() -> Outcome {
    let long = "k".repeat(1_900);
    for text in [format!("a {long}"), format!("a '{long}'"), format!("{long} ="), format!("a {}", "=".repeat(1_900))] {
        let why = refused(&text)?;
        assert!(why.len() < 300 && why.contains('\u{2026}'), "{why}");
    }
    let digits = format!("{}e999", "9".repeat(1_900));
    assert!(refused(&format!("year < {digits}"))?.len() < 300);
    Ok(())
}
