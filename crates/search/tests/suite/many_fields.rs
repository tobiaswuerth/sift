use std::time::Duration;

use sift_core::time::Deadline;
use sift_search::answer::{Learned, Refusal, Request};
use sift_search::fields::fields;
use sift_search::nearest::distance;
use sift_search::search;
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

use crate::reading::io;

type Tested = Result<(), Box<dyn std::error::Error>>;

const FIELDS_A_NOTE: usize = 40;

fn noted(kit: &Kit, notes: usize) -> Tested {
    for number in 0..notes {
        let own =
            (0..FIELDS_A_NOTE).map(|field| format!("own {number:02} {field:02}: x\n")).collect::<Vec<_>>().concat();
        kit.tree.put(&format!("n{number:02}.md"), &format!("---\nyear: {number}\nauthor.name: ann\n{own}---\ngull\n"));
    }
    kit.tree.put("title.md", "---\ntitle: one\nyear: 7\n---\ngull\n");
    kit.sync()?;
    Ok(())
}

fn answered(kit: &Kit, filter: Option<&str>, names: &[&str]) -> Result<Option<String>, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request {
        queries: vec!["gull".to_owned()],
        size: 1_000,
        filter: filter.map(str::to_owned),
        fields: names.iter().map(|name| (*name).to_owned()).collect(),
        ..Request::one("", 0)
    };
    Ok(search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?.partial)
}

fn refused(kit: &Kit, filter: &str) -> Result<String, Box<dyn std::error::Error>> {
    match answered(kit, Some(filter), &[]) {
        Err(Refusal::Request(said)) => Ok(said),
        other => Err(format!("no refusal: {other:?}").into()),
    }
}

#[test]
fn a_mistyped_field_among_a_thousand_is_refused_with_the_nearest_names_and_their_number() -> Tested {
    let kit = Kit::new()?;
    noted(&kit, 25)?;
    let said = refused(&kit, "yaer = 7")?;
    let start = "no searched collection holds the field `yaer` the filter names; they hold 1003 fields, the nearest by \
                 name: year, ";
    assert!(said.starts_with(start), "{said}");
    assert_eq!(said.matches(", ").count(), 20, "{said}");
    let within = refused(&kit, "name = ann")?;
    assert!(within.contains("the nearest by name: author.name, "), "{within}");
    let noted = answered(&kit, None, &["tilte", "yaer"])?.ok_or("a note")?;
    assert!(
        noted.starts_with(
            "no searched collection holds the fields `tilte`, `yaer` the fields name; they hold 1003 fields, the \
             nearest by name: title, year, "
        ),
        "{noted}"
    );
    Ok(())
}

#[test]
fn twenty_names_are_all_named_in_their_order_and_one_more_makes_them_the_nearest() -> Tested {
    let kit = Kit::new()?;
    let twenty: Vec<String> = (0..20).map(|number| format!("name{number:02}")).collect();
    let front = twenty.iter().map(|name| format!("{name}: x\n")).collect::<Vec<_>>().concat();
    kit.tree.put("a.md", &format!("---\n{front}---\ngull\n"));
    kit.sync()?;
    let all = format!("the filter names; they hold: {}", twenty.join(", "));
    assert!(refused(&kit, "name19x")?.ends_with(&all));
    kit.tree.put("b.md", "---\nother: x\n---\ngull\n");
    kit.sync()?;
    let said = refused(&kit, "name19x")?;
    assert!(said.contains("; they hold 21 fields, the nearest by name: name19, name09, name10, "), "{said}");
    assert!(!said.contains("other"), "{said}");
    Ok(())
}

#[test]
fn a_cut_listing_holds_the_widest_held_fields_first_and_counts_the_rest_and_a_whole_one_goes_by_name() -> Tested {
    let kit = Kit::new()?;
    noted(&kit, 3)?;
    let snapshot = kit.collection.snapshot();
    let listing = fields(&snapshot, io(&kit), 4)?;
    let names: Vec<&str> = listing.fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!((names, listing.more), (vec!["year", "author.name", "own 00 00", "own 00 01"], 119));
    let year = listing.fields.first().ok_or("year")?;
    assert_eq!((year.kind.as_str(), year.values), ("number", 4));
    let whole = fields(&snapshot, io(&kit), 123)?;
    assert_eq!((whole.fields.len(), whole.more), (123, 0));
    assert!(whole.fields.is_sorted_by(|one, next| one.name < next.name));
    assert_eq!(fields(&snapshot, io(&kit), usize::MAX)?, whole);
    let all_but_one = fields(&snapshot, io(&kit), 122)?;
    assert_eq!((all_but_one.fields.len(), all_but_one.more), (122, 1));
    Ok(())
}

fn modelled(one: &[char], other: &[char]) -> usize {
    let (Some((last, before)), Some((end, rest))) = (one.split_last(), other.split_last()) else {
        return one.len().max(other.len());
    };
    let changed = modelled(before, rest).saturating_add(usize::from(last != end));
    let moved = modelled(before, other).min(modelled(one, rest)).saturating_add(1);
    let swapped = match (before.split_last(), rest.split_last()) {
        (Some((near, start)), Some((far, begin))) if last == far && near == end => {
            modelled(start, begin).saturating_add(1)
        }
        _ => usize::MAX,
    };
    changed.min(moved).min(swapped)
}

const fn letter(drawn: u64) -> char {
    match drawn {
        0 => 'é',
        1 => 'a',
        _ => 'b',
    }
}

fn word(seeded: &mut Seeded) -> String {
    let length = seeded.below(7);
    (0..length).map(|_| letter(seeded.below(3))).collect()
}

#[test]
fn the_distance_of_two_names_agrees_with_its_definition() {
    let mut seeded = Seeded::new(71);
    for round in 0..400 {
        let (one, other) = (word(&mut seeded), word(&mut seeded));
        let letters = |name: &str| name.chars().collect::<Vec<char>>();
        assert_eq!(distance(&one, &other), modelled(&letters(&one), &letters(&other)), "{round}: {one} {other}");
    }
    assert_eq!((distance("yaer", "year"), distance("", "year"), distance("year", "year")), (1, 4, 0));
    assert_eq!(distance("published on", "published by"), 2);
}
