use sift_core::query::parsed;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn plain(text: &str) -> Result<String, Box<dyn std::error::Error>> {
    Ok(parsed(text)?.plain)
}

#[test]
fn plain_words_stay_as_written() -> Outcome {
    assert_eq!(plain("vpn access setup")?, "vpn access setup");
    Ok(())
}

#[test]
fn quotes_are_removed_and_the_phrase_stays() -> Outcome {
    assert_eq!(plain("\"lost phone\" helpdesk")?, "lost phone helpdesk");
    Ok(())
}

#[test]
fn a_left_out_word_and_the_or_word_are_dropped() -> Outcome {
    assert_eq!(plain("vpn -windows OR tunnel")?, "vpn tunnel");
    Ok(())
}

#[test]
fn a_prefix_stays_as_its_stem() -> Outcome {
    assert_eq!(plain("wire* tunnel")?, "wire tunnel");
    assert_eq!(plain("tunnel conf*")?, "tunnel conf");
    Ok(())
}

#[test]
fn every_operator_together_leaves_only_the_words() -> Outcome {
    assert_eq!(plain("\"two words\" -skip pre* OR plain")?, "two words pre plain");
    Ok(())
}

#[test]
fn only_a_single_whole_word_can_be_left_out() {
    use sift_core::query::Refused;
    let refused = |text: &str| parsed(text).map(|query| query.plain).err();
    assert_eq!(refused("cats -dog*"), Some(Refused::Left("-dog*".to_owned())));
    assert_eq!(refused("cats NOT dog*"), Some(Refused::Left("dog*".to_owned())));
    assert_eq!(refused("cats -dog"), None);
}

#[test]
fn a_prefix_needs_two_letters_before_its_star() {
    use sift_core::query::Refused;
    assert_eq!(parsed("ab*").map(|query| query.prefixes), Ok(vec!["ab".to_owned()]));
    assert_eq!(parsed("a*").map(|query| query.prefixes), Err(Refused::Prefix("a*".to_owned())));
}

#[test]
fn a_star_may_only_end_a_prefix() {
    use sift_core::query::Refused;
    let refused = |text: &str| parsed(text).map(|query| query.plain).err();
    assert_eq!(refused("ze*bra"), Some(Refused::Prefix("ze*bra".to_owned())));
    assert_eq!(refused("ze*bra*"), Some(Refused::Prefix("ze*bra*".to_owned())));
    assert_eq!(refused("cats -ze*bra"), Some(Refused::Left("-ze*bra".to_owned())));
    let told = Refused::Prefix("a-b*".to_owned()).to_string();
    assert_eq!(told, "`a-b*` is no prefix sift can search: write at least 2 letters or digits and end them with one *");
}

#[test]
fn a_word_of_several_words_cannot_be_left_out() {
    use sift_core::query::Refused;
    let refused = |text: &str| parsed(text).map(|query| query.unwanted).err();
    assert_eq!(refused("cats -red-fox"), Some(Refused::Left("-red-fox".to_owned())));
    assert_eq!(refused("cats NOT red-fox"), Some(Refused::Left("red-fox".to_owned())));
    assert_eq!(parsed("cats -snake_case").map(|query| query.unwanted), Ok(vec!["snake_case".to_owned()]));
}

#[test]
fn a_mark_that_cannot_be_seen_at_the_end_of_a_word_does_not_spoil_its_prefix() -> Outcome {
    let query = parsed("gull*\u{200b} \u{feff}sea*\u{200d} \u{200b}")?;
    assert_eq!(query.prefixes, ["gull", "sea"]);
    assert_eq!(parsed("gull \u{200b}")?.wanted, ["gull"]);
    Ok(())
}

fn fitting(text: &str) -> Option<sift_core::query::Query> {
    let ends = text.char_indices().filter(|(_, letter)| letter.is_whitespace()).map(|(place, _)| place);
    let whole = ends.filter_map(|end| parsed(text.get(..end)?).ok()).take_while(|query| !query.cut);
    whole.last()
}

#[test]
fn a_query_past_the_most_words_is_cut_where_its_longest_fitting_start_ends() -> Outcome {
    let mut random = sift_testkit::seeded::Seeded::new(7);
    for round in 0..200 {
        let mut text = String::new();
        for _ in 0..random.below(160) {
            let word = random.below(90);
            let token = match random.below(12) {
                0 => format!("\"p{word} q{word}\" "),
                1 => format!("-n{word} "),
                2 => format!("st{word}* "),
                3 => "OR ".to_owned(),
                _ => format!("w{word} "),
            };
            text.push_str(&token);
        }
        let Ok(query) = parsed(&text) else { continue };
        if !query.cut {
            continue;
        }
        let model = fitting(&text).ok_or("a cut query has a start that fits")?;
        let read = (&query.wanted, &query.unwanted, &query.phrases, &query.prefixes, &query.said);
        assert_eq!(read, (&model.wanted, &model.unwanted, &model.phrases, &model.prefixes, &model.said), "{round}");
        assert_eq!(query.plain, parsed(&text.replace('"', " "))?.plain.replace("  ", " "), "{round}");
    }
    Ok(())
}

#[test]
fn a_query_of_a_megabyte_is_read_once() -> Outcome {
    let others: Vec<String> = (0..100).map(|number| format!("word{number}")).collect();
    let text = format!("{}{}", "gull ".repeat(200_000), others.join(" "));
    let query = parsed(&text)?;
    assert_eq!((query.cut, query.wanted.len(), query.wanted.first().map(String::as_str)), (true, 64, Some("gull")));
    Ok(())
}
