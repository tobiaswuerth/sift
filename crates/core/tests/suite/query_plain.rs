use std::collections::BTreeSet;

use sift_core::query::{MOST_TERMS, parsed};
use sift_core::words::terms;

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

#[derive(Default)]
struct Expected {
    searched: BTreeSet<String>,
    wanted: Vec<String>,
    prefixes: Vec<String>,
    unwanted: Vec<String>,
    phrases: Vec<Vec<String>>,
    said: Vec<String>,
    cut: bool,
}

fn once<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

impl Expected {
    fn take(&mut self, token: &str) {
        if let Some(word) = token.strip_prefix('-') {
            return once(&mut self.unwanted, word.to_owned());
        }
        if let Some(stem) = token.strip_suffix('*') {
            if self.admits(&format!("{stem}*")) {
                once(&mut self.prefixes, stem.to_owned());
            }
            return;
        }
        let behind = self.cut;
        let words: Vec<String> = token.trim_matches('"').split(' ').map(str::to_owned).collect();
        for word in &words {
            let mut sought = terms(word);
            let fresh: BTreeSet<&String> = sought.iter().filter(|term| !self.searched.contains(*term)).collect();
            if fresh.len().saturating_add(self.searched.len()) > MOST_TERMS {
                sought.rotate_right(1);
            }
            for term in sought {
                self.admits(&term);
                self.want(term);
            }
            if self.searched.contains(word) {
                once(&mut self.said, word.clone());
            }
        }
        let begun = !behind && words.first().is_some_and(|word| self.searched.contains(word));
        if token.starts_with('"') && begun && self.phrases.len() < MOST_TERMS / 2 {
            once(&mut self.phrases, words);
        }
    }

    fn want(&mut self, term: String) {
        if self.searched.contains(&term) {
            once(&mut self.wanted, term);
        }
    }

    fn admits(&mut self, term: &str) -> bool {
        let admitted = self.searched.contains(term) || self.searched.len() < MOST_TERMS;
        if admitted {
            self.searched.insert(term.to_owned());
        }
        self.cut |= !admitted;
        admitted
    }
}

#[test]
fn a_query_past_the_most_words_is_searched_for_the_first_of_them_and_keeps_what_bounds_nothing() -> Outcome {
    let mut random = sift_testkit::seeded::Seeded::new(7);
    for round in 0..200 {
        let mut text = String::new();
        let mut model = Expected::default();
        for _ in 0..random.below(160) {
            let word = random.below(90);
            let token = match random.below(12) {
                0 => format!("\"p{word} q{word}\""),
                1 => format!("-n{word}"),
                2 => format!("st{word}*"),
                3 => "OR".to_owned(),
                _ => format!("w{word}"),
            };
            text.push_str(&token);
            text.push(' ');
            if token != "OR" {
                model.take(&token);
            }
        }
        let Ok(query) = parsed(&text) else { continue };
        if !query.cut {
            continue;
        }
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
