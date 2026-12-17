use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::query::Refused;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Lines, Refusal, Request};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Ticking;
use sift_testkit::kit::{Kit, VPN};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn an_answer_stays_within_its_size_and_names_what_it_left_out() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "# First\nzebra one\n# Second\nzebra two\n# Third\nplain\n# Fourth\nzebra zebra zebra four");
    kit.tree.put("b.md", "zebra in another document");
    kit.tree.put("c.md", "a zebra here and nothing else worth a mention");
    kit.sync()?;
    assert_eq!(kit.found("zebra")?, ["a.md:7-8", "b.md:1-1", "c.md:1-1", "a.md:1-4"]);
    let whole = kit.search("zebra", 100_000)?;
    assert_eq!(whole.hits.iter().map(|hit| hit.under.as_str()).collect::<Vec<_>>(), ["Fourth", "", "", "First"]);
    let small = kit.search("zebra", 60)?;
    assert_eq!(small.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["a.md:7-8"]);
    assert_eq!((small.left_out.clone(), small.more), (vec!["b.md:1-1".to_owned()], 2));
    let spent: usize = small.hits.iter().map(|hit| hit.at.len() + hit.under.len() + hit.text.len()).sum();
    assert!(spent + small.left_out.iter().map(String::len).sum::<usize>() <= 60);
    let none = kit.search("zebra", 0)?;
    assert_eq!((none.hits.len(), none.left_out.len(), none.more), (0, 0, 4));
    assert_eq!(kit.found("zebra -another -four")?, ["a.md:1-4", "c.md:1-1"]);
    assert_eq!(kit.found("zebra -zebra")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_query_that_cannot_be_answered_and_a_passed_deadline_say_so() -> Tested {
    let kit = Kit::filled()?;
    kit.sync()?;
    assert_eq!(kit.search("\"exact\"", 100).err(), Some(Refusal::Query(Refused::Quoted)));
    assert_eq!(kit.search("", 100).err().map(|refusal| refusal.to_string()), Some(Refused::Empty.to_string()));
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let late =
        search(&kit.pool, &kit.collection, &Request { query: "wireguard".to_owned(), size: 4000 }, passed, None)?;
    assert_eq!(
        (late.hits.len(), late.partial.as_deref()),
        (0, Some("the deadline passed before the answer was whole"))
    );
    let unknown = Refusal::Unknown("x".to_owned()).to_string();
    assert_eq!(unknown, "no document `x` is held: take the path from a search hit");
    let pointer = Refusal::Pointer("x:0".to_owned()).to_string();
    assert_eq!(pointer, "`x:0` names no lines: write a pointer as path:first-last");
    assert_eq!(Refusal::from(Failure::Missing("f".into())).to_string(), "f is missing");
    assert!(kit.clock.now().nanos() > 0);
    Ok(())
}

#[test]
fn a_pointer_reads_exactly_its_lines() -> Tested {
    let kit = Kit::filled()?;
    kit.sync()?;
    let lines = |at: &str, text: &str, rest: Option<&str>| Lines {
        at: at.to_owned(),
        text: text.to_owned(),
        rest: rest.map(str::to_owned),
    };
    assert_eq!(
        kit.read("notes/vpn.md:3-5", 4000)?,
        lines("notes/vpn.md:3-5", "Connect with the wireguard client.\n\n## Windows", None)
    );
    assert_eq!(kit.read("notes/vpn.md:5", 4000)?, lines("notes/vpn.md:5-5", "## Windows", None));
    assert_eq!(kit.read("notes/vpn.md", 4000)?, lines("notes/vpn.md:1-7", VPN.trim_end(), None));
    assert_eq!(
        kit.read("notes/vpn.md:6-99", 4000)?,
        lines("notes/vpn.md:6-7", "\nInstall the wireguard tunnel service.", None)
    );
    assert_eq!(
        kit.read("notes/vpn.md:1-7", 20)?,
        lines("notes/vpn.md:1-2", "# VPN access\n", Some("notes/vpn.md:3-7"))
    );
    assert_eq!(
        kit.read("notes/vpn.md:3-7", 5)?,
        lines("notes/vpn.md:3-3", "Connect with the wireguard client.", Some("notes/vpn.md:4-7"))
    );
    for pointer in ["notes/vpn.md:8-9", "notes/vpn.md:0-2", "notes/vpn.md:5-3"] {
        assert_eq!(kit.read(pointer, 4000).err(), Some(Refusal::Pointer(pointer.to_owned())), "{pointer}");
    }
    assert_eq!(kit.read("notes/none.md:1-2", 4000).err(), Some(Refusal::Unknown("notes/none.md".to_owned())));
    assert_eq!(kit.read("data/items.jsonl", 4000).err(), Some(Refusal::Unknown("data/items.jsonl".to_owned())));
    assert_eq!(kit.read("odd:name", 4000).err(), Some(Refusal::Unknown("odd:name".to_owned())));
    Ok(())
}

#[test]
fn a_record_held_twice_is_one_hit_that_names_its_copy() -> Tested {
    let kit = Kit::new()?;
    let line = "{\"id\": \"a\", \"text\": \"the same record\"}\n";
    kit.tree.put("one.jsonl", line);
    kit.tree.put("two.jsonl", line);
    kit.tree.touch("absent.md");
    let report = kit.sync()?;
    assert_eq!((report.added, report.passages), (2, 1));
    let answer = kit.search("record", 4000)?;
    let hit = answer.hits.first().ok_or("hit")?;
    assert_eq!((hit.at.as_str(), hit.copies.clone()), ("one.jsonl#a:1-1", vec!["two.jsonl#a".to_owned()]));
    Ok(())
}

#[test]
fn a_store_file_damaged_anywhere_is_refused_or_answers_as_before() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "# Zebra\n\nstripes in the grass");
    kit.tree.put("b.jsonl", "{\"id\": 1, \"text\": \"a zebra record\"}");
    kit.sync()?;
    let request = Request { query: "zebra stripes".to_owned(), size: 4000 };
    let expected = kit.search(&request.query, request.size)?.hits;
    assert_eq!(expected.len(), 2);
    for path in kit.files.paths() {
        for place in 0..usize::try_from(kit.files.length(&path)?)? {
            let files = Arc::new(kit.files.restarted());
            files.damage(&path, place);
            let opened = Collection::open(files, Arc::clone(&kit.clock), &PathBuf::from("store")).map(Arc::new);
            let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
            let answered =
                opened.map_err(Refusal::Store).and_then(|store| search(&kit.pool, &store, &request, deadline, None));
            let sound = match answered {
                Ok(answer) => answer.hits == expected && answer.partial.is_none(),
                Err(refusal) => matches!(refusal, Refusal::Store(Failure::Damaged(_))),
            };
            assert!(sound, "{} byte {place}", path.display());
        }
    }
    Ok(())
}

#[test]
fn a_tighter_deadline_gives_less_but_never_a_wrong_hit() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(ticking.clone())?;
    for number in 0..6 {
        kit.tree.put(&format!("{number}.md"), &format!("# Zebra {number}\n\nstripes of herd {number}"));
    }
    kit.sync()?;
    let request = Request { query: "zebra".to_owned(), size: 4000 };
    let whole = kit.search(&request.query, request.size)?;
    assert_eq!((whole.hits.len(), whole.partial.clone()), (6, None));
    let alone = Pool::start(0, Arc::clone(&kit.clock))?;
    ticking.tick(Duration::from_micros(1));
    let mut seen = BTreeSet::new();
    for budget in 0..1500 {
        let cold = Arc::new(Collection::open(kit.files.clone(), Arc::clone(&kit.clock), &PathBuf::from("store"))?);
        let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_micros(budget));
        let answer = search(&alone, &cold, &request, deadline, None)?;
        assert!(answer.hits.iter().all(|hit| whole.hits.contains(hit)), "budget {budget}");
        assert!(answer.partial.is_some() || answer.hits == whole.hits, "budget {budget}");
        seen.insert((answer.hits.len(), answer.partial.is_some()));
    }
    assert!(seen.contains(&(0, true)) && seen.contains(&(6, false)));
    assert!(seen.iter().any(|(hits, partial)| *partial && (1..6).contains(hits)), "{seen:?}");
    Ok(())
}
