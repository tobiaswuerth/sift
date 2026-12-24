use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::query::Refused;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Hit, LACKING, Learned, Lines, LinesHeld, Refusal, Request, Scope};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Ticking;
use sift_testkit::kit::{Kit, NAME, VPN, filled};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn left_out(answer: &Answer) -> bool {
    let note = answer.partial.as_deref().unwrap_or_default();
    answer.hits.is_empty() && note == format!("kit {LACKING}")
}

fn scopes_of(collection: Arc<Collection>) -> Vec<Scope> {
    vec![Scope { name: NAME.to_owned(), collection }]
}

#[test]
fn an_answer_stays_within_its_size_and_names_what_it_left_out() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "# First\nzebra one\n# Second\nzebra two\n# Third\nplain\n# Fourth\nzebra zebra zebra four");
    kit.tree.put("b.md", "zebra in another document");
    kit.tree.put("c.md", "a zebra here and nothing else worth a mention");
    kit.sync()?;
    assert_eq!(kit.found("zebra")?, ["kit/a.md:7-8", "kit/b.md:1-1", "kit/c.md:1-1", "kit/a.md:1-4"]);
    let whole = kit.search("zebra", 100_000)?;
    assert_eq!(whole.hits.iter().map(|hit| hit.under.as_str()).collect::<Vec<_>>(), ["Fourth", "", "", "First"]);
    let small = kit.search("zebra", 64)?;
    assert_eq!(small.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["kit/a.md:7-8"]);
    assert_eq!((small.left_out.clone(), small.more), (vec!["kit/b.md:1-1".to_owned()], 2));
    let spent: usize = small.hits.iter().map(|hit| hit.at.len() + hit.under.len() + hit.text.len()).sum();
    assert!(spent + small.left_out.iter().map(String::len).sum::<usize>() <= 64);
    let none = kit.search("zebra", 0)?;
    assert_eq!((none.hits.len(), none.left_out.len(), none.more), (0, 0, 4));
    assert_eq!(kit.found("zebra -another -four")?, ["kit/a.md:1-4", "kit/c.md:1-1"]);
    assert_eq!(kit.found("zebra -zebra")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_query_that_cannot_be_answered_and_a_passed_deadline_say_so() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    assert_eq!(kit.search("\"exact", 100).err(), Some(Refusal::Query(Refused::Unclosed)));
    assert_eq!(kit.search("", 100).err().map(|refusal| refusal.to_string()), Some(Refused::Empty.to_string()));
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let late = search(&kit.pool, &kit.scopes(), &Request::one("wireguard", 4000), passed, &Learned::default())?;
    assert_eq!(
        (late.hits.len(), late.partial.as_deref()),
        (0, Some("the deadline passed before the answer was whole"))
    );
    let unknown = Refusal::Unknown("x".to_owned()).to_string();
    assert_eq!(unknown, "no document `x` is held: take the pointer from a search hit");
    let pointer = Refusal::Pointer("x:0".to_owned()).to_string();
    assert_eq!(
        pointer,
        "`x:0` is not an address: write it as collection/path or collection/path#key, adding :first-last for lines"
    );
    assert_eq!(
        Refusal::from(Failure::Missing("f".into())).to_string(),
        "it could not be read from its store: ask again, and sync its collection if this stays"
    );
    assert!(kit.clock.now().nanos() > 0);
    Ok(())
}

#[test]
fn a_pointer_reads_exactly_its_lines() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let lines = |at: &str, text: &str, rest: Option<&str>| Lines {
        at: at.to_owned(),
        text: text.to_owned(),
        note: None,
        rest: rest.map(str::to_owned),
        fields: Vec::new(),
    };
    assert_eq!(
        kit.read("kit/notes/vpn.md:3-5", 4000)?,
        lines("kit/notes/vpn.md:3-5", "Connect with the wireguard client.\n\n## Windows", None)
    );
    assert_eq!(kit.read("kit/notes/vpn.md:5", 4000)?, lines("kit/notes/vpn.md:5-5", "## Windows", None));
    assert_eq!(kit.read("kit/notes/vpn.md", 4000)?, lines("kit/notes/vpn.md:1-7", VPN.trim_end(), None));
    assert_eq!(
        kit.read("kit/notes/vpn.md:6-99", 4000)?,
        lines("kit/notes/vpn.md:6-7", "\nInstall the wireguard tunnel service.", None)
    );
    assert_eq!(
        kit.read("kit/notes/vpn.md:1-7", 53)?,
        lines("kit/notes/vpn.md:1-2", "# VPN access\n", Some("kit/notes/vpn.md:3-7"))
    );
    assert_eq!(
        kit.read("kit/notes/vpn.md:3-7", 5)?,
        Lines {
            note: Some("line 3 is cut at the size: the line holds 34 bytes".to_owned()),
            ..lines("kit/notes/vpn.md:3-3", "Conne", Some("kit/notes/vpn.md:4-7"))
        }
    );
    for pointer in ["kit/notes/vpn.md:0-2", "kit/notes/vpn.md:5-3"] {
        assert_eq!(kit.read(pointer, 4000).err(), Some(Refusal::Pointer(pointer.to_owned())), "{pointer}");
    }
    let past = "kit/notes/vpn.md:8-9";
    assert_eq!(kit.read(past, 4000).err(), Some(Refusal::Past { pointer: past.to_owned(), held: LinesHeld::UpTo(7) }));
    assert_eq!(kit.read("kit/notes/none.md:1-2", 4000).err(), Some(Refusal::Unknown("kit/notes/none.md".to_owned())));
    assert_eq!(kit.read("kit/data/items.jsonl", 4000).err(), Some(Refusal::Unknown("kit/data/items.jsonl".to_owned())));
    assert_eq!(kit.read("odd:name", 4000).err(), Some(Refusal::Pointer("odd:name".to_owned())));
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
    assert_eq!((hit.at.as_str(), hit.copies.clone()), ("kit/one.jsonl#a:1-1", vec!["kit/two.jsonl#a".to_owned()]));
    Ok(())
}

#[test]
fn a_store_file_damaged_anywhere_is_refused_or_answers_as_before() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "# Zebra\n\nstripes in the grass");
    kit.tree.put("b.jsonl", "{\"id\": 1, \"text\": \"a zebra record\"}");
    kit.sync()?;
    let request = Request::one("zebra stripes", 4000);
    let expected = kit.search("zebra stripes", request.size)?.hits;
    assert_eq!(expected.len(), 2);
    for path in kit.files.faults.paths() {
        for place in 0..usize::try_from(kit.files.length(&path)?)? {
            let files = Arc::new(kit.files.faults.restarted());
            files.faults.damage(&path, place);
            let opened =
                Collection::open(files, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone)).map(Arc::new);
            let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
            let answered = opened
                .map_err(Refusal::Store)
                .and_then(|store| search(&kit.pool, &scopes_of(store), &request, deadline, &Learned::default()));
            let sound = match answered {
                Ok(answer) => (answer.hits == expected && answer.partial.is_none()) || left_out(&answer),
                Err(refusal) => refusal == Refusal::Store(Failure::Damaged(path.clone())) && manifest(&path),
            };
            assert!(sound, "{} byte {place}", path.display());
        }
    }
    Ok(())
}

fn manifest(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("MANIFEST-"))
}

#[test]
fn a_tighter_deadline_gives_less_but_never_a_wrong_hit() -> Tested {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    for number in 0..6 {
        kit.tree.put(&format!("{number}.md"), &format!("# Zebra {number}\n\nstripes of herd {number}"));
    }
    kit.sync()?;
    let request = Request::one("zebra", 4000);
    let whole = kit.search("zebra stripes", request.size)?;
    assert_eq!((whole.hits.len(), whole.partial.clone()), (6, None));
    kit.pool.close()?;
    let alone = Pool::start(0, Arc::clone(&kit.clock))?;
    ticking.tick(Duration::from_micros(1));
    let mut seen = BTreeSet::new();
    for budget in 0..1500 {
        let cold = Arc::new(Collection::open(
            Arc::<Memory>::clone(&kit.files),
            Arc::clone(&kit.clock),
            &PathBuf::from("store"),
            Arc::new(Alone),
        )?);
        let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_micros(budget));
        let answer = search(&alone, &scopes_of(cold), &request, deadline, &Learned::default())?;
        assert!(answer.hits.iter().all(|hit| whole.hits.contains(hit)), "budget {budget}");
        assert!(answer.partial.is_some() || answer.hits == whole.hits, "budget {budget}");
        seen.insert((answer.hits.len(), answer.partial.is_some()));
    }
    assert!(seen.contains(&(0, true)) && seen.contains(&(6, false)));
    assert!(seen.iter().any(|(hits, partial)| *partial && (1..6).contains(hits)), "{seen:?}");
    alone.close()?;
    Ok(())
}

#[test]
fn many_absent_words_are_named_only_as_far_as_the_size_allows_and_hits_still_fit() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "zebra stripes in the savanna");
    kit.sync()?;
    let letter = |number: u8| char::from(b'a' + number % 26);
    let unknown: Vec<String> =
        (0..60_u8).map(|number| format!("zq{}{}", letter(number / 26), letter(number))).collect();
    let query = format!("zebra {}", unknown.join(" "));
    for (size, all) in [(300, false), (1_000, true)] {
        let answer = kit.search(&query, size)?;
        assert!(answer.cost() <= size, "{size}: {} > {size}: {answer:?}", answer.cost());
        let named = answer.absent.len();
        assert_eq!((named > 0, named == 60), (true, all), "{size}: {:?}", answer.absent);
        let note = answer.partial.clone().unwrap_or_default();
        assert_eq!(note.contains(&format!("{} more absent words are not named", 60 - named)), !all, "{size}: {note}");
        assert_eq!(answer.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["kit/a.md:1-1"], "{size}");
    }
    Ok(())
}

#[test]
fn an_answer_past_its_size_leaves_out_pointers_then_hits_from_the_last_and_counts_them() {
    let hit = |at: &str| Hit {
        at: at.to_owned(),
        under: "H".to_owned(),
        text: "ten chars.".to_owned(),
        copies: vec!["c".to_owned()],
        phrasings: vec![0],
        fields: Vec::new(),
        marked: false,
        cut: false,
        focus: Some(0),
    };
    let mut answer = Answer {
        hits: vec![hit("a.md:1-1"), hit("b.md:1-1")],
        left_out: vec!["c.md:1-1".to_owned()],
        more: 2,
        partial: Some("late".to_owned()),
        ..Answer::default()
    };
    assert_eq!(answer.cost(), 2 * (8 + 1 + 10 + 1) + 8 + 4);
    answer.fit(64);
    assert_eq!((answer.hits.len(), answer.left_out.len(), answer.more), (2, 1, 2));
    answer.fit(44);
    assert_eq!((answer.hits.len(), answer.left_out.len(), answer.more), (2, 0, 3));
    answer.fit(43);
    assert_eq!(
        (answer.hits.iter().map(|placed| placed.at.as_str()).collect::<Vec<_>>(), answer.more),
        (vec!["a.md:1-1"], 4)
    );
    answer.fit(0);
    assert_eq!((answer.hits.len(), answer.more, answer.cost()), (0, 5, 4));
}

#[test]
fn a_hit_in_a_line_longer_than_the_answer_is_kept_and_cut_at_a_character_boundary() -> Tested {
    let kit = Kit::new()?;
    let line = format!("needle {}", "\u{e9}".repeat(500_000));
    kit.tree.put("long.txt", &line);
    kit.sync()?;
    for size in [64_usize, 1_000, 1_000_000] {
        let answer = kit.search("needle", size)?;
        let hit = answer.hits.first().ok_or("a hit")?;
        assert_eq!(hit.at, "kit/long.txt:1-1", "size {size}");
        assert!(hit.cut, "size {size}");
        assert!(hit.text.starts_with("needle "), "size {size}: {}", hit.text.len());
        assert!(hit.text.len() < line.len(), "size {size}");
        assert!(answer.cost() <= size, "size {size}: {} > {size}", answer.cost());
    }
    Ok(())
}
