use sift_testkit::wire::{Fixed, Route};

use crate::common::{Hosted, Site, Tested, folders, json, opened, places, search, sync};
use sift_search::answer::Missing;
use sift_serve::call::Wait;
use sift_serve::home::{Remote, Source};

fn position(text: &str, key: &str) -> Result<usize, String> {
    text.find(&format!("\"{key}\"")).ok_or_else(|| format!("no `{key}` in {text}"))
}

#[test]
fn absent_words_are_shown_after_the_note_and_before_the_hits_only_when_there_are_some() -> Tested {
    let hosted = Hosted::new()?;
    let some = hosted.post("/v1/search", "{\"query\": \"wirgeuard zzzzzz client\"}")?;
    let text = some.text();
    let (partial, absent, hits) = (position(&text, "partial")?, position(&text, "absent")?, position(&text, "hits")?);
    assert!(partial < absent && absent < hits, "{text}");
    let value = json(&some.body)?;
    assert_eq!(value.pointer("/absent/wirgeuard"), Some(&serde_json::json!("wireguard")));
    assert_eq!(value.pointer("/absent/zzzzzz"), Some(&serde_json::Value::Null));
    assert_eq!(value.pointer("/absent").and_then(|absent| absent.as_object()).map(serde_json::Map::len), Some(2));
    let none = hosted.post("/v1/search", "{\"query\": \"wireguard\"}")?.text();
    assert!(!none.contains("\"absent\""), "{none}");
    Ok(())
}

fn answering(absent: &str) -> Result<Fixed, std::io::Error> {
    let body = format!(
        "{{\"partial\": null, \"absent\": {absent}, \"hits\": [], \"omitted\": {{\"size\": [], \"more\": 0}}}}"
    );
    Fixed::start(vec![Route { path: "/v1/search", status: 200, body }])
}

fn over_two(first: &Fixed, second: &Fixed) -> Result<sift_search::answer::Answer, Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let home = site.home("home");
    let mut config = folders(&[]);
    for (name, server) in [("one", first), ("two", second)] {
        let remote = Remote { address: server.address.clone(), token: "tok".to_owned(), collection: "docs".to_owned() };
        config.collections.insert(name.to_owned(), Source::Remote(remote));
    }
    home.write(&config)?;
    let engine = opened(&home)?;
    Ok(search(&engine, &["wirgeuard"], &[], 100_000)?)
}

#[test]
fn a_word_is_absent_in_a_merged_answer_only_when_every_source_reports_it() -> Tested {
    let (one, two) = (answering("{\"wirgeuard\": \"wireguard\", \"zzzzzz\": null}")?, answering("{\"zzzzzz\": null}")?);
    assert_eq!(over_two(&one, &two)?.absent, [Missing { word: "zzzzzz".to_owned(), nearest: None }]);
    let (both_one, both_two) = (answering("{\"a\": \"b\", \"c\": null}")?, answering("{\"c\": null, \"a\": \"b\"}")?);
    assert_eq!(
        over_two(&both_one, &both_two)?.absent,
        [
            Missing { word: "a".to_owned(), nearest: Some("b".to_owned()) },
            Missing { word: "c".to_owned(), nearest: None }
        ]
    );
    let (quiet_one, quiet_two) = (answering("{\"a\": null}")?, answering("{}")?);
    assert_eq!(over_two(&quiet_one, &quiet_two)?.absent, []);
    Ok(())
}

#[test]
fn a_local_collection_that_holds_a_word_makes_it_present_whatever_a_remote_says() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let remote = answering("{\"wireguard\": null}")?;
    let home = site.home("home");
    let mut config = folders(&[("alpha", &alpha)]);
    let source = Remote { address: remote.address.clone(), token: "tok".to_owned(), collection: "docs".to_owned() };
    config.collections.insert("far".to_owned(), Source::Remote(source));
    home.write(&config)?;
    let engine = opened(&home)?;
    sync(&engine, &["alpha"], Wait::Words)?;
    let answer = search(&engine, &["wireguard"], &[], 100_000)?;
    assert_eq!(answer.absent, []);
    assert!(places(&answer).iter().any(|at| at.starts_with("alpha/vpn.md:")));
    Ok(())
}
