use std::sync::Arc;

use sift_search::answer::Answer;
use sift_serve::call::Wait;
use sift_serve::engine::Engine;
use sift_serve::home::{Remote, Source};
use sift_testkit::wire::{Fixed, Route, free_address};

use crate::common::{Hosted, Site, Tested, at, folders, json, listed, opened, places, read, search, status, sync};

const SECRET: &str = "net-secret";

/// A home that serves `alpha` and `beta` on a network door.
fn serving() -> Result<(Hosted, String), Box<dyn std::error::Error>> {
    let listen = free_address()?;
    let wanted = listen.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
        config.token = Some(SECRET.to_owned());
    })?;
    Ok((hosted, listen))
}

fn remote(address: &str, token: &str, collection: &str) -> Remote {
    Remote { address: address.to_owned(), token: token.to_owned(), collection: collection.to_owned() }
}

/// A home with the local collection `near` and the remote collection `far`.
fn facing(site: &Site, far: Remote) -> Result<Arc<Engine>, Box<dyn std::error::Error>> {
    let near = site.folder("near", &[("wire.txt", "the wireguard handbook")])?;
    let home = site.home("home-b");
    let mut config = folders(&[("near", &near)]);
    config.collections.insert("far".to_owned(), Source::Remote(far));
    home.write(&config)?;
    let engine = opened(&home)?;
    sync(&engine, &["near"], Wait::Words)?;
    Ok(engine)
}

fn cost(hit: &sift_search::answer::Hit) -> usize {
    hit.at.len() + hit.under.len() + hit.text.len()
}

#[test]
fn a_search_merges_the_hits_of_both_homes_by_turns_under_the_names_of_the_asking_home() -> Tested {
    let (far, listen) = serving()?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&listen, SECRET, "alpha"))?;
    let answer = search(&engine, &["wireguard"], &[], 100_000)?;
    let found = places(&answer);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.first().is_some_and(|at| at.starts_with("near/wire.txt:")), "{found:?}");
    assert!(found.get(1).is_some_and(|at| at.starts_with("far/vpn.md:")), "{found:?}");
    assert!(found.iter().all(|at| !at.starts_with("alpha/")));
    assert_eq!(answer.partial, None);
    let only = search(&engine, &["wireguard"], &["far"], 100_000)?;
    assert_eq!(places(&only), found.get(1..).unwrap_or_default());
    drop(far);
    Ok(())
}

#[test]
fn a_read_of_a_remote_pointer_is_forwarded_and_comes_back_under_the_local_name() -> Tested {
    let (_far, listen) = serving()?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&listen, SECRET, "alpha"))?;
    let documents = read(&engine, &["far/vpn.md", "near/wire.txt", "far/nothing.md"], 100_000)?;
    assert_eq!(documents.read.len(), 2, "{documents:?}");
    let remote = documents.read.first().ok_or("a remote read")?;
    assert!(remote.at.starts_with("far/vpn.md") && remote.text.contains("wireguard"), "{remote:?}");
    assert_eq!(documents.failed.len(), 1);
    assert_eq!(documents.failed.first().map(|(pointer, _)| pointer.as_str()), Some("far/nothing.md"));
    let cut = read(&engine, &["far/vpn.md"], 40)?;
    let rest = cut.read.first().and_then(|lines| lines.rest.clone()).ok_or("a rest pointer")?;
    assert!(rest.starts_with("far/vpn.md:"), "{rest}");
    Ok(())
}

#[test]
fn collections_through_the_asking_home_list_the_remote_one_with_where_it_lives() -> Tested {
    let (_far, listen) = serving()?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&listen, SECRET, "alpha"))?;
    let all = listed(&engine)?;
    assert_eq!(all.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["far", "near"]);
    let far = all.first().ok_or("far")?;
    assert_eq!(far.source, format!("alpha at {listen}"));
    assert_eq!(far.documents, 2);
    assert_eq!(status(&engine)?.remote.first().map(|one| one.name.as_str()), Some("far"));
    Ok(())
}

#[test]
fn a_sync_of_a_remote_collection_is_forwarded_and_reported_under_the_local_name() -> Tested {
    let (far, listen) = serving()?;
    far.site.folder("alpha", &[("new.md", "a zebrafish note")])?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&listen, SECRET, "alpha"))?;
    let synced = sync(&engine, &["far", "near"], Wait::Words)?;
    assert_eq!(synced.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["near", "far"]);
    let forwarded = synced.get(1).ok_or("far")?;
    assert_eq!((forwarded.state.as_str(), forwarded.added), ("done", 1), "{forwarded:?}");
    assert_ne!(search(&engine, &["zebrafish"], &["far"], 4_000)?.hits.len(), 0);
    let all = sync(&engine, &[], Wait::Words)?;
    assert_eq!(all.len(), 2);
    Ok(())
}

const UNREACHED: &str = "could not be reached";
const REFUSED: &str = "the token is missing or wrong";

fn noting(engine: &Engine, reason: &str) -> Tested {
    let answer = search(engine, &["wireguard"], &[], 100_000)?;
    assert!(places(&answer).iter().all(|at| at.starts_with("near/")), "{answer:?}");
    let note = answer.partial.unwrap_or_default();
    assert!(note.contains("far was left out") && note.contains(reason), "{note}");
    Ok(())
}

fn failing_read(engine: &Engine, reason: &str) -> Tested {
    let documents = read(engine, &["far/vpn.md"], 1_000)?;
    assert!(documents.failed.first().is_some_and(|(_, said)| said.contains(reason)), "{documents:?}");
    Ok(())
}

fn failing_sync(engine: &Engine, reason: &str) -> Tested {
    let synced = sync(engine, &["far"], Wait::Words)?;
    let one = synced.first().ok_or("far")?;
    assert_eq!(one.state, "failed");
    assert!(one.fault.as_deref().is_some_and(|fault| fault.contains(reason)), "{one:?}");
    Ok(())
}

fn naming(engine: &Engine, reason: &str) -> Tested {
    let all = listed(engine)?;
    assert!(all.first().is_some_and(|one| one.name == "far" && one.source.contains(reason)), "{all:?}");
    Ok(())
}

#[test]
fn a_wrong_token_gives_notes_and_failures_not_errors() -> Tested {
    let (_far, listen) = serving()?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&listen, "wrong", "alpha"))?;
    noting(&engine, REFUSED)?;
    failing_read(&engine, REFUSED)?;
    failing_sync(&engine, REFUSED)?;
    naming(&engine, REFUSED)
}

fn lost() -> Result<(Site, Arc<Engine>), Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let engine = facing(&site, remote(&free_address()?, SECRET, "alpha"))?;
    Ok((site, engine))
}

#[test]
fn an_unreachable_remote_leaves_a_note_in_a_search() -> Tested {
    noting(&lost()?.1, UNREACHED)
}

#[test]
fn an_unreachable_remote_fails_a_read_of_its_pointers() -> Tested {
    failing_read(&lost()?.1, UNREACHED)
}

#[test]
fn an_unreachable_remote_fails_a_sync_of_it_and_the_others_still_run() -> Tested {
    let both = sync(&lost()?.1, &[], Wait::Meaning)?;
    assert_eq!(
        both.iter().map(|one| (one.name.as_str(), one.state.as_str())).collect::<Vec<_>>(),
        [("near", "done"), ("far", "failed")]
    );
    Ok(())
}

#[test]
fn an_unreachable_remote_is_listed_with_why() -> Tested {
    naming(&lost()?.1, UNREACHED)
}

fn fixed_search(body: &str) -> Result<Fixed, std::io::Error> {
    Fixed::start(vec![Route { path: "/v1/search", status: 200, body: body.to_owned() }])
}

fn through(server: &Fixed, collection: &str) -> Result<(Site, Answer), Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let engine = facing(&site, remote(&server.address, "tok", collection))?;
    let answer = search(&engine, &["wireguard"], &["far"], 100_000)?;
    Ok((site, answer))
}

#[test]
fn hits_that_do_not_belong_to_the_remote_collection_are_dropped_and_the_rest_renamed() -> Tested {
    let body = json_body(
        &[
            ("docs/a.md:1-1", &["docs/z.md:1-1", "other/q.md:1-1", "docs2/y.md:1-1"]),
            ("docs2/b.md:1-1", &[]),
            ("other/c.md:1-1", &[]),
            ("docs", &[]),
        ],
        &["docs/d.md:1-9", "x/e.md:1-9", "docs/f.md:1-9"],
        "careful",
    );
    let server = fixed_search(&body)?;
    let (_site, answer) = through(&server, "docs")?;
    assert_eq!(places(&answer), ["far/a.md:1-1"]);
    assert_eq!(answer.hits.first().map(|hit| hit.copies.clone()), Some(vec!["far/z.md:1-1".to_owned()]));
    assert_eq!(answer.left_out, ["far/d.md:1-9", "far/f.md:1-9"]);
    assert_eq!(answer.partial.as_deref(), Some("far: careful"));
    Ok(())
}

fn json_body(hits: &[(&str, &[&str])], omitted: &[&str], partial: &str) -> String {
    let hits: Vec<_> = hits
        .iter()
        .map(|(at, copies)| serde_json::json!({ "at": at, "under": "u", "text": "t", "copies": copies }))
        .collect();
    serde_json::json!({ "partial": partial, "hits": hits, "omitted": { "size": omitted, "more": 0 } }).to_string()
}

#[test]
fn a_remote_search_is_asked_for_its_own_collection_with_the_token_and_a_shorter_deadline() -> Tested {
    let server = fixed_search(&json_body(&[], &[], ""))?;
    let (_site, _) = through(&server, "docs")?;
    let seen = server.seen();
    let asked = seen.first().ok_or("a request")?;
    assert_eq!((asked.path.as_str(), asked.bearer.as_str()), ("/v1/search", "tok"));
    let body = json(asked.body.as_bytes())?;
    assert_eq!(body.pointer("/collections"), Some(&serde_json::json!(["docs"])));
    assert_eq!(body.pointer("/query"), Some(&serde_json::json!(["wireguard"])));
    assert_eq!(body.pointer("/size"), Some(&serde_json::json!(100_000)));
    assert_eq!(
        body.pointer("/deadline_ms"),
        Some(&serde_json::json!(24_000)),
        "four fifths of the 30 s the asking home allows itself"
    );
    Ok(())
}

#[test]
fn an_answer_that_is_not_one_or_an_error_status_becomes_a_note() -> Tested {
    for (status, body, note) in [
        (200, "not json".to_owned(), "far was left out: the answer is not JSON"),
        (500, "{\"error\":\"boom\"}".to_owned(), "far was left out: boom"),
        (200, "[]".to_owned(), "the answer is not an object"),
    ] {
        let server = Fixed::start(vec![Route { path: "/v1/search", status, body }])?;
        let (_site, answer) = through(&server, "docs")?;
        assert!(answer.partial.unwrap_or_default().contains(note), "{note}");
    }
    Ok(())
}

#[test]
fn a_remote_read_that_answers_for_another_collection_fails_that_pointer() -> Tested {
    let reply = serde_json::json!({ "documents": [{ "at": "other/x.md:1-1", "text": "t", "rest": null }], "omitted": [], "failed": [] });
    let server = Fixed::start(vec![Route { path: "/v1/read", status: 200, body: reply.to_string() }])?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&server.address, "tok", "docs"))?;
    let documents = read(&engine, &["far/x.md"], 1_000)?;
    assert_eq!(documents.read.len(), 0);
    assert!(
        documents.failed.first().is_some_and(|(_, said)| said.contains("answered for another collection")),
        "{documents:?}"
    );
    let seen = server.seen();
    assert_eq!(
        seen.first().map(|asked| at(&json(asked.body.as_bytes()).unwrap_or_default(), "/pointers/0")),
        Some("docs/x.md".to_owned())
    );
    Ok(())
}

#[test]
fn the_merge_of_two_homes_respects_the_size_text_first_then_pointers_then_a_count() -> Tested {
    let (_far, listen) = serving()?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&listen, SECRET, "alpha"))?;
    let whole = search(&engine, &["wireguard"], &[], 100_000)?;
    let (near, far) = (whole.hits.first().ok_or("near")?, whole.hits.get(1).ok_or("far")?);
    let fits = search(&engine, &["wireguard"], &[], cost(near) + cost(far))?;
    assert_eq!((fits.hits.len(), fits.left_out.len(), fits.more), (2, 0, 0));
    let pointers = search(&engine, &["wireguard"], &[], cost(near) + far.at.len())?;
    assert_eq!(places(&pointers), [near.at.as_str()]);
    assert_eq!((pointers.left_out, pointers.more), (vec![far.at.clone()], 0));
    let counted = search(&engine, &["wireguard"], &[], cost(near))?;
    assert_eq!((places(&counted), counted.left_out.len(), counted.more), (vec![near.at.clone()], 0, 1));
    Ok(())
}

#[test]
fn a_remote_that_does_not_hold_the_collection_is_reported_in_sync_and_listing() -> Tested {
    let server = Fixed::start(vec![
        Route { path: "/v1/sync", status: 200, body: "{\"synced\": []}".to_owned() },
        Route { path: "/v1/collections", status: 200, body: "{\"collections\": []}".to_owned() },
    ])?;
    let site = Site::new()?;
    let engine = facing(&site, remote(&server.address, "tok", "docs"))?;
    let synced = sync(&engine, &["far"], Wait::Words)?;
    let one = synced.first().ok_or("far")?;
    assert_eq!((one.name.as_str(), one.state.as_str()), ("far", "failed"));
    assert_eq!(one.fault.as_deref(), Some("the remote engine did not report it"));
    let all = listed(&engine)?;
    assert!(all.first().is_some_and(|each| each.source.contains("it holds no such collection")), "{all:?}");
    Ok(())
}
