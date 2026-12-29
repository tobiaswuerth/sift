use serde_json::{Value, json};
use sift_engine::page_reply::{ModelPages, PagesByModel, PagesKnown, PagesReading, PagesTold};
use sift_engine::reply::{Reply, SyncPhase, Synced};
use sift_serve::wire::printed::shown;
use sift_store::totals::PageSum;
use sift_sync::report::Skipped;
use sift_sync::{FileNeeding, FilesLeft, HeldBack, NamedFiles, PagesEntered, WithoutRoom};

use crate::far::{searching, sync_call};
use crate::replies::{assert_round, hit, synced};
use crate::rig::Tested;
use sift_search::answer::{Answer, Hit, VersionShown};

pub(crate) fn held(documents: u64, pages_left: u64, reading: PagesReading) -> PagesTold {
    PagesTold { held: HeldBack { documents, pages_left }, reading, ..PagesTold::default() }
}

pub(crate) fn known_pages() -> PagesKnown {
    let models = vec![ModelPages { model: "kit".to_owned(), pages: 61 }];
    PagesKnown {
        told: PagesTold { at_most: true, ..held(2, 40, PagesReading::Idle) },
        read: 60,
        cut: 1,
        refused: 2,
        left_out: 5,
        by_model: PagesByModel { models, whole: true, fault: Some("the store is damaged".to_owned()) },
    }
}

fn report(pages: PagesTold) -> Synced {
    Synced { pages, ..synced(SyncPhase::Done, None) }
}

fn printed(pages: &PagesTold) -> Result<Value, Box<dyn std::error::Error>> {
    let reply = Reply::Synced(vec![report(pages.clone())]);
    assert_round(&sync_call(), &reply)?;
    let printed = serde_json::from_str::<Value>(&shown(&reply))?;
    Ok(printed.pointer("/synced/0/pages").cloned().unwrap_or_default())
}

fn assert_said(pages: &PagesTold, sentences: &[&str]) -> Tested {
    assert_eq!(printed(pages)?.pointer("/said").cloned().unwrap_or_default(), json!(sentences));
    Ok(())
}

#[test]
fn every_state_of_the_reading_survives_the_trip_and_says_in_one_line_what_happens_with_the_pages() -> Tested {
    let away = || "no agent in this test".to_owned();
    let states = [
        (PagesReading::Idle, "not being read", "`sift sync` goes on with them"),
        (
            PagesReading::Unset,
            "no reading model is set",
            "no reading model is set, and `sift sync` lets them in without",
        ),
        (
            PagesReading::Underway { finished: 3, pictures_wait: None },
            "being read",
            "the reading goes on in the engine",
        ),
        (
            PagesReading::Underway { finished: 3, pictures_wait: Some(away()) },
            "being read",
            "the reading goes on in the engine, but its pictures wait for the describing model: no agent in this test",
        ),
        (PagesReading::Waiting(away()), "waiting", "the reading waits: no agent in this test"),
        (PagesReading::Recalled(away()), "called back", "the reading was called back: no agent in this test"),
        (PagesReading::Ended(away()), "ended", "the reading ended: no agent in this test"),
    ];
    for (reading, state, further) in states {
        let pictures = if let PagesReading::Underway { pictures_wait, .. } = &reading {
            json!(pictures_wait)
        } else {
            Value::Null
        };
        let (finished, reason) = match &reading {
            PagesReading::Underway { finished, .. } => (json!(finished), Value::Null),
            PagesReading::Waiting(why) | PagesReading::Recalled(why) | PagesReading::Ended(why) => {
                (Value::Null, json!(why))
            }
            PagesReading::Idle | PagesReading::Unset => (Value::Null, Value::Null),
        };
        let told = printed(&held(2, 40, reading))?;
        let key = |key: &str| told.get(key).cloned().unwrap_or_default();
        let said = format!("2 documents are held until their 40 pages are read; {further}");
        assert_eq!(key("said"), json!([said]));
        assert_eq!((key("held_documents"), key("pages_left"), key("state")), (json!(2), json!(40), json!(state)));
        assert_eq!((key("finished"), key("why"), key("pictures_wait")), (finished, reason, pictures));
    }
    Ok(())
}

#[test]
fn what_is_held_is_counted_in_the_singular_and_the_plural() -> Tested {
    let idle = |documents, pages| held(documents, pages, PagesReading::Idle);
    let cases = [
        (idle(1, 1), "1 document is held until its last page is read; `sift sync` goes on with it"),
        (idle(1, 3), "1 document is held until its 3 pages are read; `sift sync` goes on with it"),
        (idle(2, 1), "2 documents are held until their last page is read; `sift sync` goes on with them"),
        (idle(1, 0), "1 document is held and read whole: `sift sync` lets it in"),
        (idle(3, 0), "3 documents are held and read whole: `sift sync` lets them in"),
        (
            PagesTold { at_most: true, ..idle(2, 1) },
            "2 documents are held until their pages are read, at most 1; `sift sync` goes on with them",
        ),
    ];
    for (pages, said) in cases {
        assert_said(&pages, &[said])?;
    }
    Ok(())
}

#[test]
fn pages_that_entered_unread_are_told_with_the_way_to_have_them_read() -> Tested {
    let owed =
        |documents, pages, reading| PagesTold { owed: PageSum { documents, pages }, reading, ..PagesTold::default() };
    let unset = "2 pages of 1 document are not read, as no reading model is set: `sift reader FOLDER` sets one";
    assert_said(&owed(1, 2, PagesReading::Unset), &[unset])?;
    let idle = "1 page of 1 document is not read yet: `sift sync` reads on";
    assert_said(&owed(1, 1, PagesReading::Idle), &[idle])?;
    let ended = "1 page of 1 document is not read yet; the reading ended: no agent in this test";
    assert_said(&owed(1, 1, PagesReading::Ended("no agent in this test".to_owned())), &[ended])?;
    let beside = PagesTold { owed: PageSum { documents: 1, pages: 1 }, ..held(1, 0, PagesReading::Idle) };
    assert_said(&beside, &["1 document is held and read whole: `sift sync` lets it in"])?;
    let told = printed(&owed(3, 9, PagesReading::Idle))?;
    assert_eq!(told.get("entered_unread"), Some(&json!({ "documents": 3, "pages": 9 })));
    Ok(())
}

#[test]
fn files_without_room_are_named_with_what_they_need_and_what_is_free_and_the_rest_is_counted() -> Tested {
    let needing = |path: &str, needed| FileNeeding { path: path.to_owned(), needed };
    let short = |count, free, named: &[FileNeeding]| PagesTold {
        without_room: Some(WithoutRoom { count, free, named: named.iter().cloned().collect() }),
        ..PagesTold::default()
    };
    assert_said(
        &short(1, 1, &[needing("a.pdf", 1)]),
        &["1 file waits for space on the disk of the store: `a.pdf` needs 1 byte; 1 byte is free"],
    )?;
    let several = short(3, 40, &[needing("a.pdf", 5_000), needing("b.pdf", 70)]);
    let said = "3 files wait for space on the disk of the store: `a.pdf` needs 5000 bytes, `b.pdf` needs 70 bytes and \
                1 more; 40 bytes are free";
    assert_said(&several, &[said])?;
    let named = json!([{ "path": "a.pdf", "needs_bytes": 5_000 }, { "path": "b.pdf", "needs_bytes": 70 }]);
    let wanted = json!({ "files": 3, "free_bytes": 40, "named": named });
    assert_eq!(printed(&several)?.get("without_room"), Some(&wanted));
    Ok(())
}

fn left(count: u64, files: &[&str]) -> FilesLeft {
    let skipped = |path: &&str| Skipped { path: (*path).to_owned(), reason: "changed while it was read".to_owned() };
    FilesLeft { count, named: files.iter().map(skipped).collect() }
}

fn lost(count: u64, files: &[&str]) -> NamedFiles {
    NamedFiles { count, named: files.iter().map(|path| (*path).to_owned()).collect() }
}

#[test]
fn files_left_and_readings_lost_are_named_with_why_and_the_rest_is_counted() -> Tested {
    let one = PagesTold { left: left(1, &["a.pdf"]), lost_readings: lost(1, &["b.pdf"]), ..PagesTold::default() };
    assert_said(
        &one,
        &[
            "1 file is left for the next sync: `a.pdf` (changed while it was read)",
            "what was read of 1 file was lost and is read again: `b.pdf`",
        ],
    )?;
    let four = lost(4, &["a.pdf", "b.pdf", "c.pdf", "d.pdf"]);
    assert_said(
        &PagesTold { left: left(4, &["a.pdf"]), lost_readings: four, ..PagesTold::default() },
        &[
            "4 files are left for the next sync: `a.pdf` (changed while it was read) and 3 more",
            "what was read of 4 files was lost and is read again: `a.pdf`, `b.pdf`, `c.pdf` and 1 more",
        ],
    )?;
    let many: Vec<String> = (100..200).map(|number| format!("{number}.pdf")).collect();
    let many = lost(1_000, &many.iter().map(String::as_str).collect::<Vec<_>>());
    let said = "what was read of 1000 files was lost and is read again: `100.pdf`, `101.pdf`, `102.pdf` and 997 more";
    assert_said(&PagesTold { lost_readings: many, ..PagesTold::default() }, &[said])?;
    let short = Some(WithoutRoom { count: 2, ..WithoutRoom::default() });
    assert_said(
        &PagesTold { left: left(2, &[]), without_room: short, ..PagesTold::default() },
        &["2 files wait for space on the disk of the store", "2 files are left for the next sync"],
    )
}

#[test]
fn a_reading_that_was_taken_up_again_says_so_and_what_entered_is_counted() -> Tested {
    let entered = PagesEntered { read: 4, cut: 1, refused: 2 };
    let told = PagesTold {
        taken_up: true,
        entered,
        ..held(1, 2, PagesReading::Underway { finished: 0, pictures_wait: None })
    };
    let said = [
        "a reading that was under way was called back and goes on with this sync",
        "1 document is held until its 2 pages are read; the reading goes on in the engine",
    ];
    assert_said(&told, &said)?;
    assert_eq!(printed(&told)?.get("entered"), Some(&json!({ "read": 4, "read_in_part": 1, "refused": 2 })));
    Ok(())
}

#[test]
fn nothing_is_said_of_pages_while_none_is_held_or_read() -> Tested {
    assert_eq!(printed(&PagesTold::default())?, Value::Null);
    let read = PagesTold { entered: PagesEntered { read: 1, cut: 0, refused: 0 }, ..PagesTold::default() };
    let wanted = json!({
        "held_documents": 0, "pages_left": 0, "entered": { "read": 1, "read_in_part": 0, "refused": 0 }
    });
    assert_eq!(printed(&read)?, wanted);
    Ok(())
}

#[test]
fn a_hit_of_which_a_newer_version_is_held_says_so_in_one_field_and_another_omits_it() -> Tested {
    let older = Hit { version: VersionShown::NewerHeld, ..hit("docs/a.md:1-1", &[0]) };
    let answer = Answer { hits: vec![older, hit("docs/b.md:1-1", &[0])], ..Answer::default() };
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Answer(answer.clone())))?;
    let newer = |place: usize| printed.pointer(&format!("/hits/{place}/newer")).cloned();
    assert_eq!((newer(0), newer(1)), (Some(json!("held until its pages are read")), None));
    assert_round(&searching(), &Reply::Answer(answer))
}
