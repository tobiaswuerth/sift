use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::{AnswerTime, Call, Reading, Syncing, View};
use sift_engine::config::{Config, Origin, Remote, Secret};
use sift_engine::engine::Engine;
use sift_engine::far::CallWait;
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;
use sift_engine::reply::{Described, Documents, LeftUndone, Missed, Reply, SyncPhase, Synced};
use sift_search::answer::{Answer, Hit, Lines, Missing, VersionShown};
use sift_testkit::clock::until;
use sift_testkit::kit::VPN;

use crate::fakes::{Asked, Scripted};
use crate::rig::{Rig, Tested, Wait, answered, listed, places, read, searching, settled, status, sync};

const ADDRESS: &str = "127.0.0.1:9";

pub(crate) fn remote() -> Remote {
    Remote {
        address: ADDRESS.to_owned(),
        token: Secret::new("peer"),
        collection: "shared".to_owned(),
        certificate: None,
    }
}

pub(crate) fn teamed(far: Arc<Scripted>) -> Result<(Rig, Engine), Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    rig.configure(|config| drop(config.collections.insert("team".to_owned(), Origin::Remote(remote()))))?;
    let engine = rig.engine_with(far)?;
    sync(&engine, &["notes"], Wait::Words)?;
    settled(&engine);
    Ok((rig, engine))
}

pub(crate) fn hit(at: &str, text: &str, copies: &[&str]) -> Hit {
    Hit {
        at: at.to_owned(),
        under: String::new(),
        text: text.to_owned(),
        copies: copies.iter().map(|copy| (*copy).to_owned()).collect(),
        phrasings: vec![0],
        fields: Vec::new(),
        marked: false,
        version: VersionShown::Newest,
        cut: false,
        focus: None,
    }
}

fn pointers(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn remote_answer() -> Answer {
    Answer {
        hits: vec![hit("shared/x.md:1-2", "wireguard keys rotate", &["shared/y.md:1-2", "other/z.md:1-2"])],
        left_out: pointers(&["shared/q.md:1-9", "other/w.md:1-2"]),
        partial: Some("meaning covers 50%".to_owned()),
        ..Answer::default()
    }
}

pub(crate) fn answering(answer: Answer) -> Arc<Scripted> {
    Scripted::new(move |_, _| Ok(Reply::Answer(answer.clone())))
}

fn described(name: &str, documents: u64) -> Described {
    Described { name: name.to_owned(), source: "far away".to_owned(), documents, passages: 9, ..Described::default() }
}

#[test]
fn a_search_merges_the_hits_of_the_home_and_the_remote_by_turns_under_the_local_names() -> Tested {
    let far = answering(remote_answer());
    let (_rig, engine) = teamed(Arc::clone(&far))?;
    let found = answered(&engine, &searching(&["wireguard"], &[], 4_000))?;
    assert_eq!(places(&found), ["notes/vpn.md:1-7", "team/x.md:1-2"]);
    assert_eq!(found.hits.get(1).map(|each| each.copies.clone()), Some(pointers(&["team/y.md:1-2"])));
    assert_eq!(found.left_out, ["team/q.md:1-9"]);
    assert_eq!(found.partial.as_deref(), Some("team: meaning covers 50%"));
    let asked = far.seen();
    let searches = asked.into_iter().find(|each| matches!(each.call, Call::Search(_)));
    let Some(Asked { remote: peer, call: Call::Search(sent), wait }) = searches else {
        return Err("a search was sent".into());
    };
    assert_eq!(peer, remote());
    assert_eq!((sent.collections, sent.queries), (pointers(&["shared"]), pointers(&["wireguard"])));
    assert_eq!(wait, CallWait::WhileAlive);
    Ok(())
}

#[test]
fn a_marked_remote_hit_stays_marked_under_the_local_name() -> Tested {
    let mut marked = hit("shared/x.md:1-2", "wireguard", &[]);
    marked.marked = true;
    let far = answering(Answer { hits: vec![marked], ..Answer::default() });
    let (_rig, engine) = teamed(far)?;
    let found = answered(&engine, &searching(&["wireguard"], &["team"], 4_000))?;
    assert_eq!(found.hits.first().map(|each| each.marked), Some(true));
    Ok(())
}

#[test]
fn a_search_of_the_remote_alone_returns_its_answer_under_the_local_name() -> Tested {
    let (_rig, engine) = teamed(answering(remote_answer()))?;
    let found = answered(&engine, &searching(&["wireguard"], &["team"], 4_000))?;
    assert_eq!(places(&found), ["team/x.md:1-2"]);
    assert_eq!(found.partial.as_deref(), Some("team: meaning covers 50%"));
    Ok(())
}

#[test]
fn a_remote_that_fails_answers_something_else_or_breaks_is_left_out_with_why() -> Tested {
    let cases: [(Arc<Scripted>, &str); 3] = [
        (Scripted::new(|_, _| Err(Fault::Unreachable("no engine listens".to_owned()))), "no engine listens"),
        (
            Scripted::new(|_, _| Ok(Reply::Stopping { note: None })),
            "the remote engine answered another call than the one asked",
        ),
        (
            Scripted::new(|_, _| std::panic::resume_unwind(Box::new("the line broke"))),
            "the call to the remote engine was lost: the work broke off: the line broke",
        ),
    ];
    for (far, why) in cases {
        let (_rig, engine) = teamed(far)?;
        let found = answered(&engine, &searching(&["wireguard"], &[], 4_000))?;
        assert_eq!(places(&found), ["notes/vpn.md:1-7"]);
        assert_eq!(found.partial, Some(format!("team was left out: {why}")));
    }
    Ok(())
}

#[test]
fn words_missing_from_every_answer_stay_absent_and_counts_and_pointers_are_carried() -> Tested {
    let absent =
        |words: &[&str]| words.iter().map(|word| Missing { word: (*word).to_owned(), nearest: None }).collect();
    let far = answering(Answer { absent: absent(&["zzzz"]), more: 3, ..Answer::default() });
    let (_rig, engine) = teamed(far)?;
    let found = answered(&engine, &searching(&["wireguard zzzz yyyy"], &[], 4_000))?;
    assert_eq!(found.absent.iter().map(|missing| missing.word.as_str()).collect::<Vec<_>>(), ["zzzz"]);
    assert_eq!(found.more, 3);
    Ok(())
}

#[test]
fn a_single_remote_answer_that_does_not_fit_is_cut_down_to_addresses() -> Tested {
    let long = "wireguard ".repeat(5);
    let far = answering(Answer { hits: vec![hit("shared/a.md:1-2", &long, &[])], ..Answer::default() });
    let (_rig, engine) = teamed(far)?;
    let found = answered(&engine, &searching(&["wireguard"], &["team"], 20))?;
    assert_eq!(found.hits.len(), 0);
    assert_eq!(found.left_out, ["team/a.md:1-2"]);
    assert_eq!(found.more, 0);
    Ok(())
}

#[test]
fn a_size_too_small_for_every_hit_lists_the_rest_as_addresses_and_counts_what_is_left() -> Tested {
    let long = "wireguard ".repeat(30);
    let far = answering(Answer {
        hits: vec![hit("shared/a.md:1-2", &long, &[]), hit("shared/b.md:1-2", &long, &[])],
        ..Answer::default()
    });
    let (_rig, engine) = teamed(far)?;
    let found = answered(&engine, &searching(&["wireguard"], &[], 150))?;
    assert_eq!(places(&found), ["notes/vpn.md:1-7"]);
    assert_eq!(found.left_out, ["team/a.md:1-2"]);
    assert_eq!(found.more, 1);
    Ok(())
}

#[test]
fn the_collections_of_a_remote_are_listed_under_its_local_name_with_where_they_are() -> Tested {
    let far = Scripted::new(|_, _| Ok(Reply::Collections(vec![described("other", 1), described("shared", 5)])));
    let (_rig, engine) = teamed(far)?;
    let all = listed(&engine)?;
    assert_eq!(all.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["notes", "team"]);
    let team = all.get(1).ok_or("the remote")?;
    assert_eq!((team.documents, team.passages, team.source.as_str()), (5, 9, "shared at 127.0.0.1:9"));
    assert_eq!(status(&engine)?.remote.iter().map(|each| each.documents).collect::<Vec<_>>(), [5]);
    Ok(())
}

#[test]
fn a_remote_that_holds_no_such_collection_is_unreachable_or_confused_is_listed_with_the_reason() -> Tested {
    let cases: [(Arc<Scripted>, &str); 3] = [
        (Scripted::new(|_, _| Ok(Reply::Collections(Vec::new()))), "it holds no such collection"),
        (Scripted::new(|_, _| Err(Fault::Unreachable("down".to_owned()))), "down"),
        (
            Scripted::new(|_, _| Ok(Reply::Stopping { note: None })),
            "the remote engine answered another call than the one asked",
        ),
    ];
    for (far, why) in cases {
        let (_rig, engine) = teamed(far)?;
        let team = listed(&engine)?.into_iter().find(|each| each.name == "team").ok_or("the remote")?;
        assert_eq!(team.source, "shared at 127.0.0.1:9");
        assert_eq!(team.fault.as_deref(), Some(why));
        assert_eq!(team.documents, 0);
    }
    Ok(())
}

#[test]
fn a_sync_asks_the_remote_for_its_collection_and_reports_it_under_the_local_name() -> Tested {
    let reported = Synced { name: "shared".to_owned(), phase: SyncPhase::Done, added: 4, ..Synced::default() };
    let far = Scripted::new(move |_, _| {
        Ok(Reply::Synced(vec![Synced { name: "other".to_owned(), ..Synced::default() }, reported.clone()]))
    });
    let (_rig, engine) = teamed(Arc::clone(&far))?;
    let synced = sync(&engine, &["team"], Wait::Pages)?;
    let wanted = Synced { name: "team".to_owned(), phase: SyncPhase::Done, added: 4, ..Synced::default() };
    assert_eq!(synced, [wanted]);
    let asked = far.seen();
    let sent = Call::Sync(Syncing { collections: pointers(&["shared"]), answer: Some(AnswerTime::OnceDone) });
    assert_eq!(asked.last().map(|each| (each.call.clone(), each.wait)), Some((sent, CallWait::WhileAlive)));
    engine.call(&Call::Sync(Syncing { collections: pointers(&["team"]), answer: None }))?;
    let usual = AnswerTime::Within(Duration::from_secs(50));
    let passed_on = Call::Sync(Syncing { collections: pointers(&["shared"]), answer: Some(usual) });
    assert_eq!(far.seen().last().map(|each| each.call.clone()), Some(passed_on), "the far engine answers in time too");
    Ok(())
}

#[test]
fn a_remote_sync_that_reports_nothing_fails_or_is_confused_is_reported_as_failed() -> Tested {
    let cases: [(Arc<Scripted>, &str); 3] = [
        (Scripted::new(|_, _| Ok(Reply::Synced(Vec::new()))), "the remote engine did not report it"),
        (Scripted::new(|_, _| Err(Fault::Unreachable("down".to_owned()))), "down"),
        (
            Scripted::new(|_, _| Ok(Reply::Stopping { note: None })),
            "the remote engine answered another call than the one asked",
        ),
    ];
    for (far, why) in cases {
        let (_rig, engine) = teamed(far)?;
        let synced = sync(&engine, &["team"], Wait::Words)?;
        assert_eq!(synced, [Synced::failed("team", why)]);
        assert!(Reply::Synced(synced).faulted());
    }
    Ok(())
}

pub(crate) fn reading_reply(documents: Documents) -> Arc<Scripted> {
    Scripted::new(move |_, _| Ok(Reply::Documents(documents.clone())))
}

fn lines(at: &str, rest: Option<&str>) -> Lines {
    Lines {
        at: at.to_owned(),
        text: "remote text".to_owned(),
        rest: rest.map(str::to_owned),
        note: None,
        fields: Vec::new(),
        version: VersionShown::Newest,
    }
}

#[test]
fn a_read_of_a_remote_pointer_asks_for_the_remote_name_and_answers_with_the_local_one() -> Tested {
    let documents =
        Documents { read: vec![lines("shared/doc.md:1-3", Some("shared/doc.md:4-9"))], ..Documents::default() };
    let far = reading_reply(documents);
    let (_rig, engine) = teamed(Arc::clone(&far))?;
    let answered = read(&engine, &["team/doc.md:1-3"], 1_000)?;
    assert_eq!(answered.read, [lines("team/doc.md:1-3", Some("team/doc.md:4-9"))]);
    let sent =
        Reading { pointers: pointers(&["shared/doc.md:1-3"]), size: 1_000, shape: View::Lines, fields: Vec::new() };
    assert_eq!(far.seen().last().map(|each| each.call.clone()), Some(Call::Read(sent)));
    Ok(())
}

#[test]
fn a_remote_read_that_fails_reads_nothing_or_answers_wrongly_is_missed_with_the_reason() -> Tested {
    let missed = Documents {
        failed: vec![Missed { pointer: "shared/doc.md".to_owned(), reason: "no such document".to_owned() }],
        ..Documents::default()
    };
    let elsewhere = Documents { read: vec![lines("other/doc.md:1-3", None)], ..Documents::default() };
    let cases: [(Arc<Scripted>, &str); 5] = [
        (reading_reply(missed), "no such document"),
        (reading_reply(Documents::default()), "the remote engine read nothing"),
        (reading_reply(elsewhere), "the remote engine answered another call than the one asked"),
        (
            Scripted::new(|_, _| Ok(Reply::Stopping { note: None })),
            "the remote engine answered another call than the one asked",
        ),
        (Scripted::new(|_, _| Err(Fault::Unreachable("down".to_owned()))), "down"),
    ];
    for (far, why) in cases {
        let (_rig, engine) = teamed(far)?;
        let answered = read(&engine, &["team/doc.md:1-3"], 1_000)?;
        assert_eq!(answered.failed, [Missed { pointer: "team/doc.md:1-3".to_owned(), reason: why.to_owned() }]);
    }
    Ok(())
}

#[test]
fn a_sync_naming_only_a_local_collection_never_asks_the_remote_to_sync() -> Tested {
    let far = Scripted::new(|_, _| Err(Fault::Unreachable("down".to_owned())));
    let (_rig, engine) = teamed(Arc::clone(&far))?;
    assert!(far.seen().iter().all(|asked| asked.call.name() != "sync"));
    assert!(engine.config().collections.contains_key("team"));
    Ok(())
}

#[test]
fn a_hit_cut_to_make_room_for_another_engines_still_shows_the_words_asked_for() -> Tested {
    let striped = Answer { hits: vec![hit("shared/a.md:1-1", &"stripes ".repeat(25), &[])], ..Answer::default() };
    let (rig, first) = teamed(answering(striped.clone()))?;
    let filler = |count: usize| "savanna grass ".repeat(count);
    let herds = [
        ("one.md", "zebra zebra zebra zebra".to_owned()),
        ("two.md", format!("{}zebra herd {}", filler(20), filler(10))),
    ];
    let herds: Vec<(&str, &str)> = herds.iter().map(|(name, text)| (*name, text.as_str())).collect();
    let folder = rig.folder("herds", &herds)?;
    until(|| first.close() == Ok(LeftUndone::Nothing));
    drop(first);
    rig.add("herds", &folder)?;
    let engine = rig.engine_with(answering(striped))?;
    sync(&engine, &["herds"], Wait::Words)?;
    let alone = answered(&engine, &searching(&["zebra"], &["herds"], 500))?;
    assert_eq!(alone.hits.iter().map(|hit| hit.cut).collect::<Vec<_>>(), [false, false]);
    let found = answered(&engine, &searching(&["zebra"], &["herds", "team"], 500))?;
    assert_eq!(places(&found), ["herds/one.md:1-1", "team/a.md:1-1", "herds/two.md:1-1"]);
    let last = found.hits.last().ok_or("a cut hit")?;
    assert!(last.cut && last.text.contains("zebra herd"), "{last:?}");
    assert!(found.cost() <= 500, "{}", found.cost());
    Ok(())
}

#[test]
fn every_word_that_all_answers_miss_is_named_however_many_there_are() -> Tested {
    let words: Vec<String> =
        ('a'..='h').flat_map(|one| ('a'..='j').map(move |other| format!("zq{one}{other}"))).collect();
    let absent = words.iter().map(|word| Missing { word: word.clone(), nearest: None }).collect();
    let (_rig, engine) = teamed(answering(Answer { absent, ..Answer::default() }))?;
    let (first, second) = words.split_at(40);
    let queries = [first.join(" "), second.join(" ")];
    let asked = |size: usize| answered(&engine, &searching(&[&queries[0], &queries[1]], &[], size));
    let named = |answer: &Answer| answer.absent.iter().map(|missing| missing.word.clone()).collect::<Vec<_>>();
    let found = asked(4_000)?;
    assert_eq!((named(&found), found.partial), (words.clone(), None));
    let tight = asked(200)?;
    assert!(tight.cost() <= 200 && named(&tight).len() < 80, "{tight:?}");
    assert!(tight.partial.is_some_and(|told| told.ends_with("more absent words are not named, for lack of size")));
    Ok(())
}

#[test]
fn a_running_engine_that_mounts_only_remote_collections_keeps_them_when_its_settings_are_emptied_or_lost() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| drop(config.collections.insert("team".to_owned(), Origin::Remote(remote()))))?;
    let engine = rig.engine_with(Scripted::new(|_, _| Ok(Reply::Collections(Vec::new()))))?;
    let settings = rig.home.folder.join(CONFIG);
    let kept = std::fs::read(&settings)?;
    let shown = || -> Result<_, Box<dyn std::error::Error>> {
        let shown = status(&engine)?;
        Ok((shown.remote.len(), shown.config.map(|fault| (fault.contains("is empty"), fault.contains("is missing")))))
    };
    std::fs::write(&settings, "\n")?;
    assert_eq!(shown()?, (1, Some((true, false))));
    std::fs::remove_file(&settings)?;
    assert_eq!(shown()?, (1, Some((false, true))));
    std::fs::write(&settings, kept)?;
    assert_eq!(shown()?, (1, None));
    rig.configure(|config| {
        config.collections.clear();
        config.runtime = Some("a-folder-of-libraries".into());
    })?;
    assert_eq!(shown()?, (0, None));
    std::fs::remove_file(&settings)?;
    assert_eq!((shown()?, engine.config()), ((0, None), Config::default()), "no collection is lost here");
    Ok(())
}

#[test]
fn a_listing_afar_waits_two_seconds_for_the_other_engine() -> Tested {
    let far = answering(remote_answer());
    let (_rig, engine) = teamed(Arc::clone(&far))?;
    let before = far.seen().len();
    engine.call(&Call::Collections)?;
    let asked: Vec<(Call, CallWait)> = far.seen().into_iter().skip(before).map(|each| (each.call, each.wait)).collect();
    assert_eq!(asked, [(Call::Collections, CallWait::Within(Duration::from_secs(2)))]);
    Ok(())
}
