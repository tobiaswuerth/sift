use std::time::Duration;

use serde_json::{Value, json};
use sift_core::fields::FieldValue;
use sift_engine::call::Call;
use sift_engine::page_reply::PagesReading;
use sift_engine::reply::{
    CertificateState, CertificateStatus, Described, Detail, Documents, Field, Missed, ModelStatus, Models, Reply,
    Status, SyncPhase, Synced, Textless, TextlessDocument, UnreadDocument, UnreadPages, WithoutVector,
};
use sift_sched::chain::{StageReport, Tally};
use sift_search::answer::{Answer, Hit, Lines, Missing, VersionShown, VersionShown::NewerHeld};
use sift_serve::wire::printed::shown;
use sift_sync::report::{Dropped, LongFile, Loss, Skipped};

use crate::far::{path_of, read_call, searching, sync_call, through};
use crate::pages_told::{held, known_pages};
use crate::rig::{Hosted, Tested, one_changed};

fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

pub(crate) fn hit(at: &str, phrasings: &[u32]) -> Hit {
    Hit {
        at: at.to_owned(),
        under: "VPN access > Windows".to_owned(),
        text: "Install the wireguard tunnel service.".to_owned(),
        copies: vec!["archive/vpn.md".to_owned()],
        phrasings: phrasings.to_vec(),
        fields: vec![field("tags", "net"), field("tags", "vpn"), field("tags", "wg"), field("year", "2024")],
        marked: false,
        version: VersionShown::Newest,
        cut: false,
        focus: Some(3),
    }
}

fn answer(phrasings: &[&[u32]]) -> Answer {
    Answer {
        absent: vec![
            Missing { word: "wirgeuard".to_owned(), nearest: Some("wireguard".to_owned()) },
            Missing { word: "zzzzzz".to_owned(), nearest: None },
        ],
        hits: phrasings.iter().enumerate().map(|(place, each)| hit(&format!("docs/vpn{place}.md:1-3"), each)).collect(),
        left_out: vec!["docs/mfa.md:5-9".to_owned()],
        more: 3,
        partial: Some("meaning covers 62% of the passages".to_owned()),
        steps: Vec::new(),
    }
}

fn skipped(path: &str) -> Skipped {
    Skipped { path: path.to_owned(), reason: "the file is not text".to_owned() }
}

pub(crate) fn synced(phase: SyncPhase, fault: Option<&str>) -> Synced {
    Synced {
        name: "docs".to_owned(),
        phase,
        added: 1,
        changed: 2,
        removed: 3,
        unchanged: 4,
        skipped: 5,
        skipped_files: vec![skipped("c.bin")],
        passages: 6,
        encoded: 7,
        restarts: 9,
        retaken: 10,
        numberless: 10,
        numberless_files: vec![skipped("d.md")],
        failed: vec![skipped("a.bin"), skipped("b.bin")],
        failures: 2,
        lost: vec![Loss { path: "seg/1.text".to_owned(), reason: "is damaged".to_owned() }],
        losses: 1,
        dropped: 7,
        dropped_fields: vec![Dropped { path: "a.jsonl".to_owned(), field: "gone".to_owned() }],
        long_files: vec![LongFile { path: "large.zip".to_owned(), turns: 3 }],
        note: Some("an invented card could not load it: the library is damaged".to_owned()),
        fault: fault.map(str::to_owned),
        pages: held(2, 40, PagesReading::Underway { finished: 3, pictures_wait: None }),
        elapsed_ms: 8,
    }
}

fn described(syncing: Option<SyncPhase>, fault: Option<&str>) -> Described {
    let year = Field { name: "year".to_owned(), kind: "number".to_owned(), common: vec!["2024".to_owned()], values: 2 };
    Described {
        name: "docs".to_owned(),
        source: "notes".to_owned(),
        documents: 9,
        passages: 10,
        encoded: 11,
        numberless: 3,
        fields: vec![year],
        more_fields: 12,
        note: fault.map(|_| "removed values may still be counted".to_owned()),
        syncing,
        fault: fault.map(str::to_owned),
    }
}

fn stages() -> Vec<StageReport> {
    let tally = Tally {
        units: 4,
        work: Duration::from_micros(1_500),
        busy: Duration::from_millis(2),
        ready: Duration::from_micros(300),
        starved: Duration::ZERO,
        blocked: Duration::from_secs(1),
    };
    vec![StageReport { name: "list", tally }, StageReport { name: "encode", tally }]
}

fn textless() -> Textless {
    let named = vec![
        TextlessDocument { path: "scans/a.pdf".to_owned(), pages: 9, without: 4 },
        TextlessDocument { path: "scans/b.pdf".to_owned(), pages: 2, without: 2 },
    ];
    Textless { documents: 3, pages: 7, named, whole: true, fault: Some("the store is damaged".to_owned()) }
}

fn unread() -> UnreadPages {
    let document = |path: &str, cause: &str| {
        let (path, cause) = (path.to_owned(), cause.to_owned());
        UnreadDocument { path, pages: 9, unread: 2, cause }
    };
    let named = vec![document("scans/c.pdf", "the page is torn"), document("scans/d.pdf", "")];
    UnreadPages { documents: 2, pages: 4, named, whole: true, fault: None }
}

pub(crate) fn status() -> Status {
    let detail = Detail {
        described: described(Some(SyncPhase::Merging), None),
        manifest: 12,
        segments: 13,
        dead: 14,
        encoder: Some("kit".to_owned()),
        stages: stages(),
        last: Some(synced(SyncPhase::Done, None)),
        textless: textless(),
        unread: unread(),
        pages: known_pages(),
        without_vector: WithoutVector { named: vec![skipped("d.md")], fault: Some("the store is damaged".to_owned()) },
    };
    Status {
        home: "home".to_owned(),
        settings: one_changed(),
        model: ModelStatus::Ready {
            device: "the processor".to_owned(),
            note: Some("an invented card could not load it: the library is damaged".to_owned()),
        },
        ranker: ModelStatus::Failed("the model did not start: no such folder".to_owned()),
        reader: ModelStatus::Loading,
        agents: Vec::new(),
        door: Some("127.0.0.1:7461".to_owned()),
        certificate: None,
        config: Some("home/sift.toml: is missing: restore it".to_owned()),
        tokens: Some("home/tokens.json: is not a tokens file: fix the file".to_owned()),
        collections: vec![detail],
        remote: vec![described(None, None)],
        broken: vec![described(None, Some("the store is damaged"))],
        held: vec![described(None, Some("held, named by no collection: add it again"))],
    }
}

fn lines() -> Lines {
    Lines {
        at: "docs/a.md:1-2".to_owned(),
        text: "one\ntwo".to_owned(),
        rest: Some("docs/a.md:3-9".to_owned()),
        note: Some("line 2 is cut at the size: the line holds 9000 bytes".to_owned()),
        fields: vec![field("year", "2024")],
        version: VersionShown::Newest,
    }
}

fn documents() -> Documents {
    Documents {
        read: vec![lines(), Lines { rest: None, note: None, fields: Vec::new(), version: NewerHeld, ..lines() }],
        left_out: vec!["docs/b.md".to_owned()],
        failed: vec![Missed { pointer: "docs/c.md".to_owned(), reason: "it is missing".to_owned() }],
    }
}

pub(crate) fn assert_round(call: &Call, reply: &Reply) -> Tested {
    assert_eq!(through(path_of(call), 200, &shown(reply), call)?, Ok(reply.clone()), "{}", call.name());
    Ok(())
}

#[test]
fn every_kind_of_reply_survives_the_trip_through_its_json() -> Tested {
    assert_round(&searching(), &Reply::Answer(answer(&[&[0], &[0]])))?;
    assert_round(&searching(), &Reply::Answer(answer(&[&[0, 1], &[1]])))?;
    assert_round(&searching(), &Reply::Answer(Answer::default()))?;
    assert_round(&read_call(), &Reply::Documents(documents()))?;
    assert_round(
        &Call::Collections,
        &Reply::Collections(vec![
            described(Some(SyncPhase::Meaning), None),
            described(Some(SyncPhase::Words), Some("late")),
        ]),
    )?;
    assert_round(
        &sync_call(),
        &Reply::Synced(vec![
            synced(SyncPhase::Words, None),
            synced(SyncPhase::Meaning, None),
            synced(SyncPhase::Done, Some("meaning: x")),
        ]),
    )?;
    assert_round(&Call::Status, &Reply::Status(Box::new(status())))?;
    let unset = Status { model: ModelStatus::Unset, ranker: ModelStatus::Unloaded, ..status() };
    assert_round(&Call::Status, &Reply::Status(Box::new(unset)))?;
    let loading = Status { model: ModelStatus::Loading, ranker: ModelStatus::Unset, door: None, ..status() };
    assert_round(&Call::Status, &Reply::Status(Box::new(loading)))?;
    let loaded = Models { model: status().model, ranker: ModelStatus::Failed("no library".to_owned()) };
    assert_round(&Call::Load(Duration::ZERO), &Reply::Loaded(loaded))?;
    let awaited = Models { model: ModelStatus::Unanswered("nobody listens".to_owned()), ..Models::default() };
    assert_round(&Call::Load(Duration::ZERO), &Reply::Loaded(awaited))?;
    assert_round(&Call::Load(Duration::ZERO), &Reply::Loaded(Models::default()))?;
    assert_round(&Call::Stop, &Reply::Stopping { note: None })
}

#[test]
fn the_line_of_the_doors_certificate_survives_the_trip_and_is_absent_without_one() -> Tested {
    let states = [
        (CertificateState::Sound, "sound"),
        (
            CertificateState::Early,
            "is not valid yet, so callers refuse the door until it begins: check the clock of this machine, or put a \
             certificate that is valid now and its key in the place of these files",
        ),
        (
            CertificateState::Ending,
            "ends within 7 days: put a new certificate and its key in the place of these files, and the door shows \
             it without a restart",
        ),
        (
            CertificateState::Ended,
            "has ended, so callers refuse the door: put a new certificate and its key in the place of these files, \
             and the door shows it without a restart",
        ),
        (CertificateState::Unfit("`door.key`: it is missing".to_owned()), "`door.key`: it is missing"),
    ];
    for (state, said) in states {
        let (begins, ends) = ("2027-01-15 08:00:00 UTC".to_owned(), "2030-03-17 17:46:40 UTC".to_owned());
        let file = "home/door.pem".to_owned();
        let certificate = Some(CertificateStatus { file, begins: Some(begins), ends: Some(ends), state });
        let reply = Reply::Status(Box::new(Status { certificate, ..status() }));
        assert_round(&Call::Status, &reply)?;
        let line = json!({
            "file": "home/door.pem", "begins": "2027-01-15 08:00:00 UTC", "ends": "2030-03-17 17:46:40 UTC", "state": said
        });
        assert_eq!(serde_json::from_str::<Value>(&shown(&reply))?.pointer("/certificate"), Some(&line));
    }
    let without = serde_json::from_str::<Value>(&shown(&Reply::Status(Box::new(status()))))?;
    assert_eq!(without.pointer("/certificate"), None);
    Ok(())
}

#[test]
fn an_answer_omits_the_default_halves_of_its_omitted_block() -> Tested {
    let listed = Answer { left_out: vec!["docs/b.md".to_owned()], more: 0, ..Answer::default() };
    let size_only = serde_json::from_str::<Value>(&shown(&Reply::Answer(listed)))?;
    assert_eq!(size_only.pointer("/omitted"), Some(&json!({ "size": ["docs/b.md"] })));
    let more = Answer { left_out: Vec::new(), more: 3, ..Answer::default() };
    let more_only = serde_json::from_str::<Value>(&shown(&Reply::Answer(more)))?;
    assert_eq!(more_only.pointer("/omitted"), Some(&json!({ "more": 3 })));
    let neither = serde_json::from_str::<Value>(&shown(&Reply::Answer(Answer::default())))?;
    assert_eq!(neither.pointer("/omitted"), None);
    Ok(())
}

#[test]
fn a_marked_hit_carries_mark_and_an_unmarked_one_omits_the_field() -> Tested {
    let mut marked = hit("docs/a.md:1-1", &[0]);
    marked.marked = true;
    let answer = Answer { hits: vec![marked, hit("docs/b.md:1-1", &[0])], ..Answer::default() };
    assert_round(&searching(), &Reply::Answer(answer.clone()))?;
    let shown = serde_json::from_str::<Value>(&shown(&Reply::Answer(answer)))?;
    assert_eq!(shown.pointer("/hits/0/mark"), Some(&json!(true)));
    assert_eq!(shown.pointer("/hits/1/mark"), None);
    Ok(())
}

#[test]
fn a_sync_report_with_no_failures_omits_the_count_and_the_skipped_list() -> Tested {
    let quiet = Synced { failures: 0, failed: vec![skipped("a.bin")], ..synced(SyncPhase::Done, None) };
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![quiet])))?;
    assert_eq!(printed.pointer("/synced/0/failures"), None);
    assert_eq!(printed.pointer("/synced/0/failed"), None);
    assert_eq!(printed.pointer("/synced/0/skipped_files/0/path"), Some(&json!("c.bin")));
    assert_eq!(printed.pointer("/synced/0/lost/0/path"), Some(&json!("seg/1.text")));
    assert_eq!(printed.pointer("/synced/0/losses"), Some(&json!(1)));
    let hosted = Hosted::new()?;
    let (status, body) = hosted.value("/v1/sync", "{\"collections\": [\"alpha\"]}")?;
    assert_eq!(status, 200);
    assert_eq!(body.pointer("/synced/0/failures"), None);
    assert_eq!(body.pointer("/synced/0/failed"), None);
    Ok(())
}

#[test]
fn a_sync_report_counts_the_new_starts_of_the_model_and_omits_a_count_of_none() -> Tested {
    let renewed = Synced { restarts: 2, retaken: 3, ..synced(SyncPhase::Done, None) };
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![renewed])))?;
    assert_eq!(printed.pointer("/synced/0/restarts"), Some(&json!(2)));
    assert_eq!(printed.pointer("/synced/0/retaken"), Some(&json!(3)));
    let calm = Synced { restarts: 0, retaken: 0, ..synced(SyncPhase::Done, None) };
    let quiet = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![calm])))?;
    assert_eq!([quiet.pointer("/synced/0/restarts"), quiet.pointer("/synced/0/retaken")], [None, None]);
    Ok(())
}

#[test]
fn a_sync_report_names_the_files_that_took_more_than_one_turn_and_omits_them_where_there_is_none() -> Tested {
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![synced(SyncPhase::Done, None)])))?;
    assert_eq!(printed.pointer("/synced/0/long_files"), Some(&json!([{ "path": "large.zip", "turns": 3 }])));
    let short = Synced { long_files: Vec::new(), ..synced(SyncPhase::Done, None) };
    let quiet = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![short])))?;
    assert_eq!(quiet.pointer("/synced/0/long_files"), None);
    Ok(())
}

#[test]
fn a_sync_report_with_failures_keeps_the_count_and_the_skipped_list() -> Tested {
    let failed = Synced { failures: 2, failed: vec![skipped("a.bin")], ..synced(SyncPhase::Done, None) };
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Synced(vec![failed])))?;
    assert_eq!(printed.pointer("/synced/0/failures"), Some(&json!(2)));
    let named = json!([{ "path": "a.bin", "reason": "the file is not text" }]);
    assert_eq!(printed.pointer("/synced/0/failed"), Some(&named));
    Ok(())
}

#[test]
fn a_status_shows_the_pages_without_text_of_each_collection() -> Tested {
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Status(Box::new(status()))))?;
    let listed = json!([
        { "path": "scans/a.pdf", "pages": 9, "without_text": 4 },
        { "path": "scans/b.pdf", "pages": 2, "without_text": 2 }
    ]);
    let wanted = json!({
        "documents": 3, "pages": 7, "listed": listed, "counted_whole": true, "fault": "the store is damaged"
    });
    assert_eq!(printed.pointer("/collections/0/pages_without_text"), Some(&wanted));
    Ok(())
}

#[test]
fn a_status_names_the_documents_with_pages_that_could_not_be_read_and_the_cause() -> Tested {
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Status(Box::new(status()))))?;
    let listed = json!([
        { "path": "scans/c.pdf", "pages": 9, "unread": 2, "cause": "the page is torn" },
        { "path": "scans/d.pdf", "pages": 9, "unread": 2 }
    ]);
    let wanted = json!({ "documents": 2, "pages": 4, "listed": listed, "counted_whole": true });
    assert_eq!(printed.pointer("/collections/0/pages_unread"), Some(&wanted));
    Ok(())
}

#[test]
fn a_status_with_no_page_without_text_omits_the_list_and_the_fault() -> Tested {
    let mut clean = status();
    for detail in &mut clean.collections {
        detail.textless = Textless::default();
    }
    let printed = serde_json::from_str::<Value>(&shown(&Reply::Status(Box::new(clean.clone()))))?;
    let wanted = json!({ "documents": 0, "pages": 0, "counted_whole": false });
    assert_eq!(printed.pointer("/collections/0/pages_without_text"), Some(&wanted));
    assert_round(&Call::Status, &Reply::Status(Box::new(clean)))
}

#[test]
fn a_status_of_an_engine_that_says_nothing_of_pages_without_text_reads_as_none_counted() -> Tested {
    let body = r#"{"home": "h", "collections": [{"name": "docs"}]}"#;
    let Reply::Status(status) = through("/v1/status", 200, body, &Call::Status)?? else {
        return Err("no status".into());
    };
    assert_eq!(status.collections.first().map(|detail| detail.textless.clone()), Some(Textless::default()));
    assert_eq!(status.collections.first().map(|detail| detail.unread.clone()), Some(UnreadPages::default()));
    Ok(())
}

#[test]
fn a_status_names_only_the_stages_the_engine_knows_and_clamps_the_times_it_reads() -> Tested {
    let body = r#"{"home": "h", "model": "", "ranker": "none", "collections": [{"name": "docs", "stages": [
        {"stage": "list", "units": 1, "work_ms": 1e300, "busy_ms": -5.0, "ready_ms": 2.5},
        {"stage": "invented", "units": 9}]}]}"#;
    let Reply::Status(status) = through("/v1/status", 200, body, &Call::Status)?? else {
        return Err("no status".into());
    };
    let tally = Tally { units: 1, work: Duration::MAX, ready: Duration::from_micros(2_500), ..Tally::default() };
    let wanted = vec![StageReport { name: "list", tally }];
    assert_eq!(status.collections.first().map(|detail| detail.stages.clone()), Some(wanted));
    assert_eq!((status.model, status.ranker), (ModelStatus::Unset, ModelStatus::Unset));
    Ok(())
}
