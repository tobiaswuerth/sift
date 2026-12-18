use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_search::fields::Field;
use sift_serve::door::token_from;
use sift_serve::engine::{Engine, Options};
use sift_serve::home::{Config, Remote, Source};
use sift_store::lock::Lock;
use sift_testkit::wire::{Canned, Fixed, Route};

use crate::common::{Site, Tested, folders, listed, opened, options, read, search};

fn remote(address: &str) -> Remote {
    Remote { address: address.to_owned(), token: "t".to_owned(), collection: "alpha".to_owned() }
}

/// An engine whose only collection, `far`, lives behind `far`; its calls to it wait `deadline` at most.
fn facing(site: &Site, far: Remote, deadline: Duration) -> Result<Arc<Engine>, Box<dyn std::error::Error>> {
    let home = site.home("home");
    let mut config = Config::default();
    config.collections.insert("far".to_owned(), Source::Remote(far));
    home.write(&config)?;
    Ok(Arc::new(Engine::open(home, Options { deadline, ..options() })?))
}

fn route(path: &'static str, status: u16, body: &str) -> Route {
    Route { path, status, body: body.to_owned() }
}

const HITS: &str = r#"{"partial": null, "hits": [{"at": "alpha/a.md:1-1", "under": "", "for": [0, 1], "text": "t"}], "omitted": {"size": [], "more": 0}}"#;
const COLLECTIONS: &str = r#"{"collections": [{"name": "alpha", "source": "s", "documents": 2, "passages": 3, "encoded": 0, "fields": [{"name": "year", "kind": "number", "common": ["2024", "2020"], "values": 2}, {"name": "bare"}], "syncing": null, "fault": null}]}"#;

#[test]
fn a_remote_hit_found_by_two_phrasings_and_a_collection_with_fields_are_decoded() -> Tested {
    let fixed = Fixed::start(vec![route("/v1/search", 200, HITS), route("/v1/collections", 200, COLLECTIONS)])?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&fixed.address), Duration::from_secs(30))?;
    let found = search(&engine, &["one", "two"], &[], 4_000)?;
    assert_eq!(
        found.hits.iter().map(|hit| (hit.at.as_str(), hit.phrasings.clone())).collect::<Vec<_>>(),
        [("far/a.md:1-1", vec![0, 1])]
    );
    let all = listed(&engine)?;
    let fields = all.first().map_or_default(|each| each.fields.clone());
    let year = Field {
        name: "year".to_owned(),
        kind: "number".to_owned(),
        common: vec!["2024".to_owned(), "2020".to_owned()],
        values: 2,
    };
    let bare = Field { name: "bare".to_owned(), ..Field::default() };
    assert_eq!(fields, [year, bare]);
    Ok(())
}

#[test]
fn a_remote_refusal_that_is_no_json_is_reported_as_the_text_it_sent() -> Tested {
    let fixed = Fixed::start(vec![route("/v1/read", 500, "the disk is full")])?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&fixed.address), Duration::from_secs(30))?;
    let documents = read(&engine, &["far/a.md:1-1"], 4_000)?;
    assert_eq!(documents.failed, [("far/a.md:1-1".to_owned(), "the disk is full".to_owned())]);
    Ok(())
}

fn left_out_of(reply: &[u8], hold: Duration, deadline: Duration) -> Result<String, Box<dyn std::error::Error>> {
    let canned = Canned::start(reply.to_vec(), hold)?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&canned.address), deadline)?;
    Ok(search(&engine, &["one"], &[], 4_000)?.partial.unwrap_or_default())
}

#[test]
fn a_remote_that_answers_without_a_numeric_status_is_left_out_saying_so() -> Tested {
    let note = left_out_of(b"HTTP/1.1 abc X\r\nContent-Length: 0\r\n\r\n", Duration::ZERO, Duration::from_secs(30))?;
    assert!(note.starts_with("far was left out: ") && note.contains("answered without a status"), "{note}");
    Ok(())
}

#[test]
fn a_remote_that_stops_in_the_middle_of_its_answer_is_left_out_as_having_broken_off() -> Tested {
    let reply = b"HTTP/1.1 200 X\r\nContent-Length: 100\r\n\r\nshort";
    let note = left_out_of(reply, Duration::from_secs(3), Duration::from_millis(300))?;
    assert!(note.starts_with("far was left out: ") && note.contains("broke off the call"), "{note}");
    Ok(())
}

#[test]
fn a_collection_whose_store_another_process_holds_is_listed_as_broken_with_who_holds_it() -> Tested {
    let site = Site::new()?;
    let notes = site.folder("alpha", &[("a.md", "amber cedar")])?;
    let home = site.home("home");
    home.write(&folders(&[("alpha", &notes)]))?;
    fs::create_dir_all(home.store("alpha"))?;
    let _held = Lock::hold(&home.store("alpha"))?;
    let engine = opened(&home)?;
    let all = listed(&engine)?;
    let fault = all.first().and_then(|each| each.fault.clone()).unwrap_or_default();
    assert!(fault.contains("another sift process owns the store"), "{fault}");
    Ok(())
}

#[test]
fn a_token_comes_from_the_bytes_it_is_given_and_a_source_that_cannot_give_them_is_told() {
    let made = token_from(|bytes: &mut [u8]| {
        bytes.fill(0xab);
        Ok::<(), String>(())
    });
    assert_eq!(made, Ok("ab".repeat(24)));
    let refused = token_from(|_: &mut [u8]| Err("no entropy"));
    assert_eq!(refused, Err("no random token could be made: no entropy".to_owned()));
}

#[test]
fn a_source_names_its_folder_only_when_it_is_one() {
    let folder = Source::Folder(Path::new("notes").to_path_buf());
    assert_eq!(folder.folder(), Some(Path::new("notes")));
    assert_eq!(Source::Remote(remote("127.0.0.1:1")).folder(), None);
}

#[test]
fn answers_of_two_remotes_merge_their_counts_without_overflow_and_their_absent_words_within_bounds() -> Tested {
    let absent: Vec<String> = (0..1_000).map(|number| format!("\"w{number}\": null")).collect();
    let body = format!(
        r#"{{"partial": null, "absent": {{{}}}, "hits": [], "omitted": {{"size": [], "more": 18446744073709551615}}}}"#,
        absent.join(", ")
    );
    let (one, two) =
        (Fixed::start(vec![route("/v1/search", 200, &body)])?, Fixed::start(vec![route("/v1/search", 200, &body)])?);
    let site = Site::new()?;
    let home = site.home("home");
    let mut config = Config::default();
    config.collections.insert("one".to_owned(), Source::Remote(remote(&one.address)));
    config.collections.insert("two".to_owned(), Source::Remote(remote(&two.address)));
    home.write(&config)?;
    let engine = Arc::new(Engine::open(home, options())?);
    let found = search(&engine, &["w0"], &[], 4_000)?;
    assert_eq!(found.more, u64::MAX);
    assert!(found.absent.len() <= 64 && found.absent.iter().any(|(word, _)| word == "w0"), "{}", found.absent.len());
    Ok(())
}

#[test]
fn a_remote_that_says_nothing_before_the_deadline_is_left_out_saying_so() -> Tested {
    let silent = Fixed::slow(vec![route("/v1/search", 200, HITS)], Duration::from_secs(3))?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&silent.address), Duration::from_millis(300))?;
    let found = search(&engine, &["one"], &[], 4_000)?;
    let note = found.partial.unwrap_or_default();
    assert!(note.starts_with("far was left out: ") && note.contains("did not answer within"), "{note}");
    Ok(())
}

#[test]
fn a_closing_host_answers_the_calls_it_has_taken_before_it_is_gone() -> Tested {
    let slow = Fixed::slow(vec![route("/v1/search", 200, HITS)], Duration::from_secs(1))?;
    let far = remote(&slow.address);
    let hosted = crate::common::Hosted::over(|config| {
        config.collections.insert("far".to_owned(), Source::Remote(far));
    })?;
    let (address, token) = (hosted.address.clone(), hosted.token.clone());
    let asking = std::thread::spawn(move || {
        sift_testkit::wire::request(
            &address,
            "/v1/search",
            Some(&token),
            "{\"query\": \"one\", \"collections\": [\"far\"]}",
        )
    });
    // The engine's first sync called the remote too: the search is in hand once the remote is asked to search.
    sift_testkit::clock::until(|| slow.seen().iter().any(|seen| seen.path == "/v1/search"));
    let closing = std::time::Instant::now();
    drop(hosted.host);
    let waited = closing.elapsed();
    let answer = asking.join().map_err(|_| "the asking thread panicked")??;
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert!(waited >= Duration::from_millis(300), "the host closed after {waited:?}, before its call was answered");
    Ok(())
}

#[test]
fn a_remote_that_ignores_the_size_is_cut_to_it() -> Tested {
    let text = "w".repeat(3_000);
    let hits: Vec<String> = (0..10)
        .map(|number| format!(r#"{{"at": "alpha/{number}.md:1-1", "under": "", "for": [0], "text": "{text}"}}"#))
        .collect();
    let body = format!(r#"{{"partial": null, "hits": [{}], "omitted": {{"size": [], "more": 0}}}}"#, hits.join(", "));
    let wide = Fixed::start(vec![route("/v1/search", 200, &body)])?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&wide.address), Duration::from_secs(30))?;
    let found = search(&engine, &["one"], &[], 4_000)?;
    assert!(found.cost() <= 4_000, "{} of 4000", found.cost());
    assert_eq!((found.hits.len(), found.left_out.len()), (1, 9));
    Ok(())
}

#[test]
fn a_remote_note_counts_against_the_size() -> Tested {
    let text = "w".repeat(300);
    let hits: Vec<String> = (0..10)
        .map(|number| format!(r#"{{"at": "alpha/{number}.md:1-1", "under": "", "for": [0], "text": "{text}"}}"#))
        .collect();
    let note = "n".repeat(3_000);
    let body =
        format!(r#"{{"partial": "{note}", "hits": [{}], "omitted": {{"size": [], "more": 0}}}}"#, hits.join(", "));
    let wide = Fixed::start(vec![route("/v1/search", 200, &body)])?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&wide.address), Duration::from_secs(30))?;
    let found = search(&engine, &["one"], &[], 4_000)?;
    assert!(found.cost() <= 4_000, "{} of 4000", found.cost());
    assert!(found.partial.as_deref().is_some_and(|said| said.contains(&note)), "{:?}", found.partial);
    assert!(found.hits.len() < 10 && !found.left_out.is_empty(), "{} hits", found.hits.len());
    Ok(())
}
