use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::{Call, Reading, Wait};
use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::fault::Fault;
use sift_engine::reply::{Documents, Reply};
use sift_search::answer::{Lines, Refusal};
use sift_store::failure::Failure;
use sift_testkit::kit::{MFA, VPN};

use crate::fakes::Scripted;
use crate::rig::{Rig, Tested, read, reading, sync};

fn synced(rig: &Rig) -> Result<sift_engine::engine::Engine, Box<dyn std::error::Error>> {
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    Ok(engine)
}

#[test]
fn a_read_of_no_pointer_or_of_too_many_says_how_many_to_give() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let many: Vec<&str> = vec!["notes/vpn.md:1-2"; 21];
    for (pointers, given) in [(Vec::new(), 0), (many, 21)] {
        let fault = engine.call(&reading(&pointers, 1_000)).err().ok_or("a fault")?;
        assert_eq!(fault, Fault::Misasked(format!("give between 1 and 20 pointers, not {given}")));
    }
    Ok(())
}

#[test]
fn a_pointer_that_names_nothing_held_is_missed_with_the_reason_and_the_others_are_read() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let documents = read(&engine, &["notes/ghost.md:1-2", "ghost/x.md:1-2", "notes/mfa.txt:1-1"], 4_000)?;
    assert_eq!(documents.read.len(), 1);
    let missed: Vec<(&str, &str)> =
        documents.failed.iter().map(|missed| (missed.pointer.as_str(), missed.reason.as_str())).collect();
    let held = |path: &str| format!("no document `{path}` is held: take the pointer from a search hit");
    assert_eq!(
        missed,
        [("notes/ghost.md:1-2", held("notes/ghost.md").as_str()), ("ghost/x.md:1-2", held("ghost/x.md").as_str())]
    );
    Ok(())
}

#[test]
fn a_read_of_exactly_twenty_pointers_reads_them_all() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let many = vec!["notes/mfa.txt:1-1"; 20];
    let documents = read(&engine, &many, 4_000)?;
    assert_eq!(documents.read.len(), 20);
    assert_eq!(documents.failed.len(), 0);
    assert_eq!(documents.left_out.len(), 0);
    Ok(())
}

#[test]
fn once_the_size_is_used_up_the_pointers_left_come_back_as_addresses() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let documents = read(&engine, &["notes/vpn.md:1-2", "notes/mfa.txt:1-1", "notes/vpn.md:1-2"], 40)?;
    let lines = |at: &str, text: &str, rest: Option<&str>| Lines {
        at: at.to_owned(),
        text: text.to_owned(),
        rest: rest.map(str::to_owned),
        note: None,
        fields: Vec::new(),
    };
    let wanted = Documents {
        read: vec![lines("notes/vpn.md:1-2", "# VPN access\n", None)],
        left_out: vec!["notes/mfa.txt:1-1".to_owned(), "notes/vpn.md:1-2".to_owned()],
        failed: Vec::new(),
    };
    assert_eq!(documents, wanted);
    Ok(())
}

#[test]
fn the_pointers_of_one_read_share_a_budget_that_counts_addresses_rests_notes_and_fields() -> Tested {
    let rig = Rig::new()?;
    let head = format!("---\nauthor: {}\n---\n", "a".repeat(200));
    let folder = rig.folder("notes", &[("long.md", &format!("{head}alpha\nbeta")), ("next.md", "gamma")])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let asked = |size: usize| {
        let Call::Read(plain) = reading(&["notes/long.md", "notes/next.md"], size) else { return Err("a read") };
        Ok(Call::Read(Reading { fields: vec!["author".to_owned()], ..plain }))
    };
    let spent = |lines: &Lines| {
        let fields: usize = lines.fields.iter().map(|field| field.name.len() + field.value.len()).sum();
        let said = lines.rest.as_ref().map_or(0, String::len) + lines.note.as_ref().map_or(0, String::len);
        lines.at.len() + lines.text.len() + said + fields
    };
    let Reply::Documents(all) = engine.call(&asked(4_000)?)? else { return Err("documents".into()) };
    let first = all.read.first().map(spent).ok_or("the first document")?;
    assert!(first > 206, "{first}");
    for (size, read) in [(first, 1), (first + 21, 1), (first + 22, 2)] {
        let Reply::Documents(some) = engine.call(&asked(size)?)? else { return Err("documents".into()) };
        assert_eq!((some.read.len(), some.left_out.len()), (read, 2 - read), "size {size}");
    }
    Ok(())
}

#[test]
fn the_pointers_of_one_read_share_one_deadline_and_none_is_asked_for_once_it_has_passed() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| {
        let remote = Remote {
            address: "127.0.0.1:9".to_owned(),
            token: Secret::new("peer"),
            collection: "shared".to_owned(),
            certificate: None,
        };
        config.collections.insert("team".to_owned(), Origin::Remote(remote));
    })?;
    let clock = Arc::clone(&rig.clock);
    let far = Scripted::new(move |_, _| {
        clock.advance(Duration::from_secs(20));
        Err(Fault::Unreachable("down".to_owned()))
    });
    let engine = rig.engine_with(Arc::<Scripted>::clone(&far))?;
    let answered = read(&engine, &["team/a.md", "team/b.md", "team/c.md"], 1_000)?;
    let patience: Vec<Duration> = far.seen().iter().map(|asked| asked.patience).collect();
    assert_eq!(patience, [Duration::from_secs(32), Duration::from_secs(12)]);
    let reasons: Vec<&str> = answered.failed.iter().map(|missed| missed.reason.as_str()).collect();
    assert_eq!(reasons, ["down", "down", "the time ran out before it was read: ask again, or for less at once"]);
    Ok(())
}

#[test]
fn a_read_that_fails_on_the_store_says_so_in_one_sentence_without_the_place() {
    let told = |failure: Failure| Fault::from(Refusal::Store(failure));
    let sentence = "it could not be read from its store: ask again, and sync its collection if this stays";
    let refused = Failure::Refused { path: "home/seg/1.text".into(), reason: "no permission".to_owned() };
    assert_eq!(told(refused), Fault::Refused(sentence.to_owned()));
    assert_eq!(told(Failure::Missing("home/seg/1.text".into())), Fault::Failed(sentence.to_owned()));
    let late = "the time ran out before it was read: ask again, or for less at once";
    assert_eq!(told(Failure::Late("home/seg/1.text".into())), Fault::Failed(late.to_owned()));
}

#[test]
fn a_missed_pointer_is_repeated_only_by_its_beginning() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let missed = read(&engine, &[&format!("notes/{}", "x".repeat(50_000))], 1_000)?.failed;
    let lengths: Vec<bool> = missed.iter().map(|one| one.pointer.len() < 1_010 && one.reason.len() < 1_100).collect();
    assert_eq!(lengths, [true]);
    Ok(())
}

#[test]
fn a_read_of_one_document_holds_its_address_rest_note_and_fields_within_the_size() -> Tested {
    let rig = Rig::new()?;
    let matter = format!("---\nauthor: {}\n---\n", "a".repeat(200));
    let text = format!("{matter}{}\n{}", "b".repeat(5_000), "short\n".repeat(200));
    let folder = rig.folder("notes", &[("long.md", &text)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let asked = |pointer: &str, size: usize| {
        let Call::Read(plain) = reading(&[pointer], size) else { return Err("a read") };
        Ok(Call::Read(Reading { fields: vec!["author".to_owned()], ..plain }))
    };
    let held = |lines: &Lines| {
        let fields: usize = lines.fields.iter().map(|field| field.name.len() + field.value.len()).sum();
        let beside = [&lines.rest, &lines.note].map(|said| said.as_ref().map_or(0, String::len));
        lines.at.len() + lines.text.len() + beside.iter().sum::<usize>() + fields
    };
    for (pointer, noted, least) in [("notes/long.md:4-204", true, 1_000), ("notes/long.md:5-204", false, 994)] {
        let Reply::Documents(found) = engine.call(&asked(pointer, 1_000)?)? else { return Err("documents".into()) };
        let lines = found.read.first().ok_or("a document")?;
        assert_eq!((lines.fields.len(), lines.rest.is_some(), lines.note.is_some()), (1, true, noted), "{pointer}");
        assert!((least..=1_000).contains(&held(lines)), "{pointer}: {}", held(lines));
    }
    let Reply::Documents(tight) = engine.call(&asked("notes/long.md:4-204", 100)?)? else {
        return Err("documents".into());
    };
    let kept: Vec<usize> = tight.read.iter().map(|lines| lines.text.len()).collect();
    assert_eq!(kept, [64]);
    Ok(())
}

#[test]
fn a_later_pointer_whose_first_line_does_not_fit_is_left_out_and_not_cut() -> Tested {
    let rig = Rig::new()?;
    let long = "b".repeat(5_000);
    let folder = rig.folder("notes", &[("long.md", &long), ("short.md", "alpha"), ("small.md", "gamma")])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let found = read(&engine, &["notes/short.md", "notes/long.md", "notes/small.md"], 1_000)?;
    let texts: Vec<&str> = found.read.iter().map(|lines| lines.text.as_str()).collect();
    assert_eq!((texts, found.left_out), (vec!["alpha", "gamma"], vec!["notes/long.md".to_owned()]));
    let alone = read(&engine, &["notes/long.md"], 1_000)?;
    assert_eq!(alone.read.first().map(Lines::cost), Some(1_000));
    Ok(())
}
