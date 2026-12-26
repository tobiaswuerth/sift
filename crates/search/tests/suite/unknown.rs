use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_search::answer::{Answer, LACKING, LATE, Learned, Missing, Refusal, Request, Scope};
use sift_search::read::{Excerpt, View, read};
use sift_search::{search, search_beside};
use sift_store::files::Files;
use sift_store::manifest::{lex_name, text_name};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;

use crate::buried::{buried, fielded};
use crate::hurried::Hurried;
use crate::models::ferries;
use crate::unreadable::{Fate, IN_PART, refusing};

type Tested = Result<(), Box<dyn std::error::Error>>;

pub(crate) fn within(kit: &Kit, request: &Request, scopes: &[Scope], learned: &Learned) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(&kit.pool, scopes, request, deadline, learned)
}

fn half_lost() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "the gull cries");
    kit.sync()?;
    kit.tree.put("b.md", "a zebra herd grazes");
    kit.sync()?;
    let lost = kit.collection.snapshot().manifest().segments.last().map(|segment| segment.id).ok_or("a segment")?;
    let files = Arc::new(kit.files.faults.restarted());
    files.faults.damage(&PathBuf::from("store").join(text_name(lost)), 0);
    kit.again(&files)
}

#[test]
fn nothing_is_called_absent_while_a_part_of_a_searched_collection_is_lost() -> Tested {
    let kit = half_lost()?;
    for query in ["zebra", "zebrb", "zeb*", "\"gull zebra\"", "\"zebra herd\" gull", "qqzz gull"] {
        let answer = kit.search(query, 4_000)?;
        let told = Some(format!("kit {LACKING}"));
        assert_eq!((answer.absent, answer.partial), (Vec::<Missing>::new(), told), "{query}");
    }
    Ok(())
}

fn coloured() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = fielded()?;
    kit.tree.put("later.md", "---\ncolour: blue\n---\na common plover");
    kit.sync()?;
    assert_eq!(kit.collection.snapshot().parts().len(), 2);
    Ok(kit)
}

#[test]
fn a_filter_on_a_field_whose_first_look_fails_is_answered_from_the_segments_that_hold_it() -> Tested {
    let kit = coloured()?;
    let request = Request { filter: Some("colour = blue".to_owned()), ..Request::one("common", 4_000) };
    let shut = Scope { name: "shut".to_owned(), collection: refusing(&kit, ".lex", Fate::ShutOnce)? };
    let answer = within(&kit, &request, &[shut], &Learned::default())?;
    let places: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    assert_eq!((places, answer.partial.as_deref()), (vec!["shut/later.md:1-4"], Some(IN_PART)));
    Ok(())
}

#[test]
fn a_filter_on_a_field_whose_first_look_is_late_is_not_refused() -> Tested {
    let kit = coloured()?;
    for (filter, fields, count) in [(Some("colour = blue"), &[][..], 1), (None, &["colour".to_owned()][..], 22)] {
        let late = Scope { name: "shut".to_owned(), collection: refusing(&kit, ".lex", Fate::LateOnce)? };
        let filter = filter.map(str::to_owned);
        let request = Request { filter, fields: fields.to_vec(), ..Request::one("common", 4_000) };
        let answer = within(&kit, &request, &[late], &Learned::default())?;
        assert_eq!((answer.hits.len(), answer.partial.as_deref()), (count, Some(LATE)));
    }
    Ok(())
}

#[test]
fn a_read_with_fields_is_not_failed_by_a_file_of_another_collection() -> Tested {
    let kit = fielded()?;
    let open = Kit::new()?;
    open.tree.put("a.md", "---\nkind: note\n---\nalpha");
    open.sync()?;
    let mut scopes = open.scopes();
    scopes.push(Scope { name: "shut".to_owned(), collection: refusing(&kit, ".lex", Fate::Shut)? });
    let deadline = Deadline::within(open.clock.as_ref(), Duration::from_secs(30));
    let fields = ["colour".to_owned(), "kind".to_owned()];
    let lines = read(&scopes, "kit/a.md:4", Excerpt { shape: &View::Lines, size: 100, fields: &fields }, deadline)?;
    assert_eq!((lines.text.as_str(), lines.fields.len()), ("alpha", 1));
    Ok(())
}

#[test]
fn a_collection_that_was_never_synced_says_so_in_the_answer_of_the_search_itself() -> Tested {
    let kit = Kit::new()?;
    assert_eq!(kit.search("gull", 4_000)?.partial.as_deref(), Some("kit holds nothing yet: sync fills it"));
    Ok(())
}

#[test]
fn a_damaged_file_waits_for_the_turn_of_no_collection_but_its_own() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "a zebra herd");
    kit.sync()?;
    let hurt = kit.collection.snapshot().manifest().segments.last().map(|segment| segment.id).ok_or("a segment")?;
    let files = Arc::new(kit.files.faults.restarted());
    let open = kit.again(&files)?;
    files.faults.damage(&Path::new("store").join(text_name(hurt)), 30);
    let storage = Arc::new(Memory::from(Arc::clone(&kit.clock)));
    let busy = Collection::open(storage, Arc::clone(&kit.clock), Path::new("elsewhere"), Arc::new(Alone))?;
    let mut scopes = vec![Scope { name: "busy".to_owned(), collection: Arc::new(busy) }];
    scopes.extend(open.scopes());
    let first = Arc::clone(&scopes.first().ok_or("a scope")?.collection);
    let turn = first.turn();
    let answer = within(&open, &Request::one("zebra", 4_000), &scopes, &Learned::default())?;
    drop(turn);
    assert_eq!(open.collection.snapshot().damaged().len(), 1, "{answer:?}");
    Ok(())
}

#[test]
fn a_read_that_ran_out_of_time_does_not_wait_for_a_turn() -> Tested {
    let kit = ferries()?;
    let cold = Collection::open(
        Arc::<Memory>::clone(&kit.files),
        Arc::clone(&kit.clock),
        Path::new("store"),
        Arc::new(Alone),
    )?;
    let scopes = [Scope { name: "cold".to_owned(), collection: Arc::new(cold) }];
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let turn = scopes.iter().map(|scope| scope.collection.turn()).collect::<Vec<_>>();
    let late = read(&scopes, "cold/a.md", Excerpt { shape: &View::Lines, size: 100, fields: &[] }, passed);
    drop(turn);
    let told = late.err().map(|refusal| refusal.to_string());
    assert_eq!(told.as_deref(), Some("the time ran out before it was read: ask again, or for less at once"));
    Ok(())
}

fn beginnings(count: u32) -> Vec<String> {
    let letters = || ('a'..='z').map(String::from);
    let all = letters().flat_map(|one| letters().map(move |other| format!("{one}{other}")));
    all.zip(0..count).map(|(beginning, _)| beginning).collect()
}

fn wordy(count: u32) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for beginning in beginnings(count) {
        let words: Vec<String> = beginnings(65).iter().map(|ending| format!("{beginning}q{ending}")).collect();
        kit.tree.put(&format!("{beginning}.txt"), &words.join(" "));
    }
    kit.sync()?;
    Ok(kit)
}

#[test]
fn five_wide_beginnings_are_named_and_the_rest_are_counted() -> Tested {
    let kit = wordy(7)?;
    let asked = |count: u32| beginnings(count).iter().map(|one| format!("{one}q*")).collect::<Vec<_>>().join(" ");
    let named = |one: &str| format!("`{one}q*` matched 65 words: the 64 most common were searched");
    let five = beginnings(5).iter().map(|one| named(one)).collect::<Vec<_>>().join("; ");
    assert_eq!(kit.search(&asked(5), 100_000)?.partial, Some(five.clone()));
    let rest = "2 more beginnings matched more words than are searched: the 64 most common of each were";
    assert_eq!(kit.search(&asked(7), 100_000)?.partial, Some(format!("{five}; {rest}")));
    Ok(())
}

#[test]
fn words_that_only_removed_passages_may_hold_are_not_counted_as_matched() -> Tested {
    let kit = Kit::new()?;
    let words = |from: usize, to: usize| {
        let all = beginnings(170);
        all.iter().take(to).skip(from).map(|ending| format!("aq{ending}")).collect::<Vec<_>>().join(" ")
    };
    kit.tree.put("kept.txt", &words(0, 70));
    kit.tree.put("gone.txt", &words(70, 170));
    buried(&kit, &["gone.txt"])?;
    let told = "`aq*` matched at least 65 words: the 64 most common were searched";
    assert_eq!(kit.search("aq*", 100_000)?.partial.as_deref(), Some(told));
    Ok(())
}

#[test]
fn five_missing_fields_are_named_shortened_and_the_rest_are_counted() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "a gull");
    kit.sync()?;
    let filter = |count: u32| {
        let tests: Vec<String> = beginnings(count).iter().map(|key| format!("{key}{} = 1", "x".repeat(200))).collect();
        Some(tests.join(" or "))
    };
    let named = |one: &String| format!("kit holds no field `{one}{}\u{2026}`", "x".repeat(98));
    let five = beginnings(5).iter().map(named).collect::<Vec<_>>().join("; ");
    let rest = "2 more fields the filter names are missing in the same way";
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    for (count, told) in [(5, five.clone()), (7, format!("{five}; {rest}"))] {
        let request = Request { filter: filter(count), ..Request::one("gull", 4_000) };
        let answer = search_beside(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
        assert_eq!(answer.partial, Some(told));
    }
    Ok(())
}

#[test]
fn where_not_one_field_could_be_read_none_is_named() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("gone.md", "---\ncolour: red\n---\ncommon gull");
    kit.tree.put("held.md", "common tern");
    buried(&kit, &["gone.md"])?;
    let shut = Scope { name: "shut".to_owned(), collection: refusing(&kit, ".lex", Fate::Shut)? };
    let request = Request { fields: vec!["other".to_owned()], ..Request::one("common", 4_000) };
    let told = within(&kit, &request, &[shut], &Learned::default())?.partial.unwrap_or_default();
    let unread =
        "no searched collection holds the field `other` the fields name; not all the fields they hold could be read; ";
    assert!(told.starts_with(unread), "{told}");
    Ok(())
}

#[test]
fn fields_that_could_not_be_read_are_not_said_to_be_none() -> Tested {
    let kit = fielded()?;
    let shut = Scope { name: "shut".to_owned(), collection: refusing(&kit, ".lex", Fate::Shut)? };
    let request = Request { fields: vec!["other".to_owned()], ..Request::one("common", 4_000) };
    let told = within(&kit, &request, &[shut], &Learned::default())?.partial.unwrap_or_default();
    assert!(
        told.starts_with(
            "no searched collection holds the field `other` the fields name; not all the fields they hold could be read"
        ),
        "{told}"
    );
    let open = Kit::new()?;
    open.tree.put("a.md", "---\nkind: note\n---\ncommon");
    open.sync()?;
    let mut both = open.scopes();
    both.push(Scope { name: "shut".to_owned(), collection: refusing(&kit, ".lex", Fate::Shut)? });
    let some = within(&kit, &request, &both, &Learned::default())?.partial.unwrap_or_default();
    assert!(some.contains("not all the fields they hold could be read, among them: author, kind; "), "{some}");
    Ok(())
}

#[test]
fn damage_met_while_a_question_is_refused_is_handed_on_and_the_question_is_asked_anew() -> Tested {
    let kit = fielded()?;
    let first = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let path = Path::new("store").join(lex_name(first));
    let request = Request { filter: Some("nosuch = 1".to_owned()), ..Request::one("common", 4_000) };
    let mut forsaken = 0;
    for place in 0..usize::try_from(kit.files.length(&path)?)? {
        let files = Arc::new(kit.files.faults.restarted());
        let storage = Arc::<Memory>::clone(&files);
        let clock = Arc::clone(&kit.clock);
        let open = Arc::new(Collection::open(storage, clock, Path::new("store"), Arc::new(Alone))?);
        files.faults.damage(&path, place);
        let scopes = [Scope { name: "kit".to_owned(), collection: Arc::clone(&open) }];
        let asked = within(&kit, &request, &scopes, &Learned::default());
        let lost = !open.snapshot().damaged().is_empty();
        assert_eq!(asked.is_err(), !lost, "byte {place}: {asked:?}");
        forsaken += usize::from(lost);
    }
    assert!(forsaken > 0, "no byte of the file was met by the refusal");
    Ok(())
}

#[test]
fn the_words_to_leave_out_are_looked_up_only_until_the_deadline() -> Tested {
    let hurried = Hurried::over(Arc::default(), |kit| {
        kit.tree.put("a.md", "a zebra herd");
        kit.sync().map(drop)?;
        Ok(())
    })?;
    let asking = |count: u32| {
        let unwanted: Vec<String> = beginnings(count).iter().map(|word| format!("-un{word}")).collect();
        [format!("zebra {}", unwanted.join(" "))]
    };
    let least = |count: u32| hurried.least(&asking(count), |counted| counted.answer.partial.is_none());
    let (one, many) = (least(1)?, least(61)?);
    assert!(one + 60 <= many, "{one} {many}");
    for budget in one..many {
        let told = hurried.within(&asking(61), budget)?.answer.partial;
        assert_eq!(told.as_deref(), Some(LATE), "{budget} of {many}");
    }
    Ok(())
}
