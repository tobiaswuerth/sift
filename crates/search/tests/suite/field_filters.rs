use std::sync::Arc;
use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::{Answer, Form, Learned, Refusal, Request, Scope};
use sift_search::fields::fields;
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::seeded::Seeded;

use crate::learned;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

fn note(year: &str, kind: &str, body: &str) -> String {
    format!("---\nyear: {year}\ntype: {kind}\n---\n{body}\n")
}

fn gulls() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("a.md", &note("2020", "note", "the gull cries"));
    kit.tree.put("b.md", &note("2024", "memo", "a gull in flight"));
    kit.tree.put("c.md", "a gull without any fields");
    kit.tree.put("d.md", "---\ntags: [sea, \"wide sky\"]\nday: 2024-05-17\n---\nthe gull glides");
    kit.sync()?;
    Ok(kit)
}

fn asked(
    scopes: &[Scope],
    kit: &Kit,
    filter: Option<&str>,
    encoder: Option<&Arc<dyn Encoder>>,
) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request {
        queries: vec!["gull".to_owned()],
        size: 100_000,
        filter: filter.map(str::to_owned),
        compact: false,
        fields: Vec::new(),
    };
    search(&kit.pool, scopes, &request, deadline, &learned::from(encoder))
}

fn names(answer: &Answer) -> Vec<String> {
    let mut found: Vec<String> = answer.hits.iter().map(|hit| path(&hit.at)).collect();
    found.sort_unstable();
    found
}

fn passing(kit: &Kit, filter: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    Ok(names(&asked(&kit.scopes(), kit, Some(filter), None)?))
}

#[test]
fn without_a_filter_every_document_with_the_word_is_returned() -> Tested {
    let kit = gulls()?;
    assert_eq!(names(&asked(&kit.scopes(), &kit, None, None)?), ["a.md", "b.md", "c.md", "d.md"].map(str::to_owned));
    Ok(())
}

#[test]
fn a_comparison_returns_only_the_documents_whose_field_passes() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "year >= 2022")?, ["b.md"]);
    assert_eq!(passing(&kit, "year < 2022")?, ["a.md"]);
    assert_eq!(passing(&kit, "year = 2024")?, ["b.md"]);
    assert_eq!(passing(&kit, "type = Note")?, ["a.md"]);
    assert_eq!(passing(&kit, "year > 9")?, ["a.md", "b.md"]);
    Ok(())
}

#[test]
fn not_equal_also_passes_documents_without_the_field() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "type != note")?, ["b.md", "c.md", "d.md"]);
    Ok(())
}

#[test]
fn a_bare_field_passes_the_documents_that_hold_it_and_not_negates() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "year")?, ["a.md", "b.md"]);
    assert_eq!(passing(&kit, "not year")?, ["c.md", "d.md"]);
    Ok(())
}

#[test]
fn and_or_and_parentheses_combine_tests() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "(type = note or type = memo) and year < 2023")?, ["a.md"]);
    assert_eq!(passing(&kit, "type = note or tags = sea")?, ["a.md", "d.md"]);
    assert_eq!(passing(&kit, "type = note and type = memo")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn list_items_and_dates_are_values_of_their_field() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "tags = sea")?, ["d.md"]);
    assert_eq!(passing(&kit, "tags = \"wide sky\"")?, ["d.md"]);
    assert_eq!(passing(&kit, "day = 2024")?, ["d.md"]);
    assert_eq!(passing(&kit, "day > 2024-05-01")?, ["d.md"]);
    assert_eq!(passing(&kit, "day < 2024-05")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_month_meets_its_days_a_quoted_value_only_itself_and_kinds_do_not_mix() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "day = 2024-05")?, ["d.md"]);
    assert_eq!(passing(&kit, "day = \"2024-05\"")?, Vec::<String>::new());
    assert_eq!(passing(&kit, "day >= \"2024\"")?, ["d.md"]);
    assert_eq!(passing(&kit, "type = \"m*\"")?, Vec::<String>::new());
    assert_eq!(passing(&kit, "type > 5")?, Vec::<String>::new());
    assert_eq!(passing(&kit, "type > \"5\"")?, ["a.md", "b.md"]);
    assert_eq!(passing(&kit, "year > note")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_star_matches_a_run_of_letters_with_equals() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "type = m*")?, ["b.md"]);
    assert_eq!(passing(&kit, "type = *o*")?, ["a.md", "b.md"]);
    assert_eq!(passing(&kit, "type = x*")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_filter_that_cannot_be_read_is_refused() -> Tested {
    let kit = gulls()?;
    let refused = asked(&kit.scopes(), &kit, Some("year >="), None);
    let Err(Refusal::Filter(why)) = refused else { return Err("the filter was accepted".into()) };
    assert_eq!(why.0, "`year >=` lacks a value");
    Ok(())
}

#[test]
fn a_filter_that_cannot_be_read_is_told_in_words() -> Tested {
    let kit = gulls()?;
    let refused = asked(&kit.scopes(), &kit, Some("year >="), None);
    assert_eq!(
        refused.err().map(|refusal| refusal.to_string()),
        Some(
            "the filter cannot be read: `year >=` lacks a value; write e.g. year >= 2024 and type = \"note\""
                .to_owned()
        )
    );
    Ok(())
}

fn with_fields(kit: &Kit, names: &[&str], form: Form) -> Result<Answer, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request {
        queries: vec!["flight".to_owned()],
        size: 100_000,
        filter: None,
        compact: form == Form::Bare,
        fields: names.iter().map(|name| (*name).to_owned()).collect(),
    };
    search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
}

fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

#[test]
fn a_hit_carries_the_named_fields_of_its_document_and_no_others() -> Tested {
    let kit = gulls()?;
    let named = with_fields(&kit, &[" Year ", "absent"], Form::Whole)?;
    let hits: Vec<(&str, &[FieldValue])> =
        named.hits.iter().map(|hit| (hit.at.as_str(), hit.fields.as_slice())).collect();
    assert_eq!(hits, [("kit/b.md:1-5", &[field("year", "2024")][..])]);
    assert_eq!(
        named.partial.as_deref(),
        Some("no searched collection holds the field `absent` the fields name; they hold: day, tags, type, year")
    );
    let bare = with_fields(&kit, &["type", "year"], Form::Bare)?;
    let held: Vec<(&str, &str, &[FieldValue])> =
        bare.hits.iter().map(|hit| (hit.at.as_str(), hit.text.as_str(), hit.fields.as_slice())).collect();
    assert_eq!(held, [("kit/b.md:1-5", "", &[field("year", "2024"), field("type", "memo")][..])]);
    assert_eq!(bare.partial, None);
    let none = with_fields(&kit, &[], Form::Whole)?;
    assert_eq!(none.hits.iter().map(|hit| hit.fields.len()).collect::<Vec<_>>(), [0]);
    Ok(())
}

#[test]
fn unknown_fields_are_named_once_with_the_fields_the_collections_hold() -> Tested {
    let kit = gulls()?;
    let answer = with_fields(&kit, &["missing", "gone", "year"], Form::Whole)?;
    assert_eq!(
        answer.partial.as_deref(),
        Some(
            "no searched collection holds the fields `gone`, `missing` the fields name; they hold: day, tags, type, year"
        )
    );
    assert_eq!(answer.hits.len(), 1);
    Ok(())
}

#[test]
fn a_search_with_fields_past_its_deadline_still_answers_late() -> Tested {
    let kit = gulls()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let request = Request {
        queries: vec!["flight".to_owned()],
        size: 100_000,
        filter: None,
        compact: false,
        fields: vec!["year".to_owned()],
    };
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    assert_eq!(answer.hits, []);
    assert_eq!(answer.partial.as_deref(), Some("the deadline passed before the answer was whole"));
    Ok(())
}

#[test]
fn a_read_refuses_fields_no_collection_holds_naming_them_and_the_held_ones() -> Tested {
    let kit = gulls()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let names = ["year".to_owned(), "absent".to_owned()];
    let excerpt = Excerpt { shape: &View::Lines, size: 1_000, fields: &names };
    let refused = read(&kit.scopes(), "kit/b.md", excerpt, deadline).err();
    assert_eq!(
        refused,
        Some(Refusal::Request(
            "no searched collection holds the field `absent` the fields name; they hold: day, tags, type, year"
                .to_owned()
        ))
    );
    Ok(())
}

#[test]
fn a_read_carries_the_named_fields_of_its_document() -> Tested {
    let kit = gulls()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let names = ["TYPE".to_owned()];
    let excerpt = Excerpt { shape: &View::Lines, size: 1_000, fields: &names };
    let lines = read(&kit.scopes(), "kit/b.md", excerpt, deadline)?;
    assert_eq!(lines.fields, [field("type", "memo")]);
    Ok(())
}

#[test]
fn a_field_no_collection_holds_is_refused_naming_it_and_the_held_ones() -> Tested {
    let kit = gulls()?;
    let refused = asked(&kit.scopes(), &kit, Some("author = ann"), None);
    let expected = "no searched collection holds the field `author` the filter names; they hold: day, tags, type, year";
    assert_eq!(refused.err(), Some(Refusal::Request(expected.to_owned())));
    let bare = Kit::new()?;
    bare.tree.put("x.txt", "a gull");
    bare.sync()?;
    let none = asked(&bare.scopes(), &bare, Some("year"), None);
    let said = "no searched collection holds the field `year` the filter names; they hold: none";
    assert_eq!(none.err(), Some(Refusal::Request(said.to_owned())));
    Ok(())
}

#[test]
fn a_collection_lacking_a_field_others_hold_is_named_in_partial() -> Tested {
    let (alpha, beta) = (gulls()?, Kit::new()?);
    beta.tree.put("z.txt", "a gull of the bay");
    beta.sync()?;
    let scopes = vec![
        Scope { name: "alpha".to_owned(), collection: Arc::clone(&alpha.collection) },
        Scope { name: "beta".to_owned(), collection: Arc::clone(&beta.collection) },
    ];
    let answer = asked(&scopes, &alpha, Some("year >= 2022"), None)?;
    let found = names(&answer);
    assert_eq!(found, ["b.md"]);
    assert_eq!(answer.partial.as_deref(), Some("beta holds no field `year`"));
    Ok(())
}

#[test]
fn a_filter_bars_documents_on_the_meaning_leg_too() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", &note("2020", "note", "the car stands in the garage"));
    kit.tree.put("b.md", &note("2024", "memo", "a car in the garage"));
    kit.tree.put("c.md", "a car without fields");
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["gull", "car"]])));
    encode(&kit, &encoder, EVERY)?;
    let open = asked(&kit.scopes(), &kit, None, Some(&encoder))?;
    assert_eq!(names(&open), ["a.md", "b.md", "c.md"].map(str::to_owned));
    let shut = asked(&kit.scopes(), &kit, Some("year >= 2022"), Some(&encoder))?;
    assert_eq!(names(&shut), ["b.md"]);
    let none = asked(&kit.scopes(), &kit, Some("type = memo and year < 2000"), Some(&encoder))?;
    assert!(none.hits.is_empty(), "{:?}", none.hits);
    Ok(())
}

#[test]
fn the_fields_of_a_collection_list_kind_common_values_and_count() -> Tested {
    let kit = Kit::new()?;
    for (number, kind) in ["note", "note", "note", "memo", "memo", "log", "a", "b", "c"].iter().enumerate() {
        let year = if number == 0 { "2020" } else { "2024" };
        kit.tree.put(&format!("n{number}.md"), &note(year, kind, &format!("word{number}")));
    }
    kit.tree.put("dated.md", "---\nwhen: 2024-05-17\n---\ntext");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let held = fields(kit.collection.io(deadline), &kit.collection.snapshot())?;
    let names: Vec<&str> = held.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(names, ["type", "when", "year"]);
    let year = held.iter().find(|field| field.name == "year").ok_or("year")?;
    assert_eq!(
        (year.kind.as_str(), year.values, year.common.clone()),
        ("number", 2, vec!["2024".to_owned(), "2020".to_owned()])
    );
    let kind = held.iter().find(|field| field.name == "type").ok_or("type")?;
    assert_eq!((kind.kind.as_str(), kind.values), ("text", 6));
    assert_eq!(kind.common, ["note", "memo", "a", "b", "c"]);
    let when = held.iter().find(|field| field.name == "when").ok_or("when")?;
    assert_eq!((when.kind.as_str(), when.values), ("date", 1));
    Ok(())
}

#[test]
fn only_text_of_digits_signs_points_and_exponents_is_a_number() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\ncode: nan\nsize: 1e3\nmark: inf\n---\ntext");
    kit.tree.put("b.md", "---\ncode: inf\nsize: -2.5\nmark: 7\n---\ntext");
    kit.tree.put("c.md", "---\nsize: +4\n---\ntext");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let held = fields(kit.collection.io(deadline), &kit.collection.snapshot())?;
    let kinds: Vec<(&str, &str)> = held.iter().map(|field| (field.name.as_str(), field.kind.as_str())).collect();
    assert_eq!(kinds, [("code", "text"), ("mark", "text"), ("size", "number")]);
    Ok(())
}

fn path(pointer: &str) -> String {
    let whole = pointer.rsplit_once(':').map_or(pointer, |(path, _)| path);
    whole.split_once('/').map_or(whole, |(_, rest)| rest).to_owned()
}

#[test]
fn only_values_of_digits_and_date_marks_that_are_long_enough_make_a_date_field() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\nauthor: gullfeather\nmark: tt\nshort: 2024-1\nwhen: 2024-05-17T10:30\n---\ntext");
    kit.tree.put("b.md", "---\nauthor: harbourmaster\nmark: t\nshort: 2024-2\nwhen: 2025-01-02\n---\ntext");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let held = fields(kit.collection.io(deadline), &kit.collection.snapshot())?;
    let kinds: Vec<(&str, &str)> = held.iter().map(|field| (field.name.as_str(), field.kind.as_str())).collect();
    assert_eq!(kinds, [("author", "text"), ("mark", "text"), ("short", "text"), ("when", "date")]);
    Ok(())
}

#[test]
fn an_ignorable_mark_before_a_space_does_not_keep_a_value_from_its_field() -> Tested {
    let kit = gulls()?;
    assert_eq!(passing(&kit, "type = \"\u{200b} note\"")?, ["a.md"]);
    assert_eq!(passing(&kit, "type = \u{200b}note*")?, ["a.md"]);
    assert_eq!(passing(&kit, "type >= \"\u{200b} note\"")?, ["a.md"]);
    Ok(())
}

#[test]
fn decorated_values_agree_on_both_filter_paths() -> Tested {
    let kit = gulls()?;
    let marks = ["\u{200b}", "\u{200d}", "\u{feff}", "\u{00ad}"];
    let mut random = Seeded::new(248);
    for _ in 0..120 {
        let decoration = |draw: &mut Seeded| -> String {
            let spaces = " ".repeat(usize::try_from(draw.below(3)).unwrap_or(0));
            let first = marks.get(usize::try_from(draw.below(4)).unwrap_or(0)).copied().unwrap_or("");
            let second = marks.get(usize::try_from(draw.below(4)).unwrap_or(0)).copied().unwrap_or("");
            format!("{spaces}{first}{second}{spaces}")
        };
        let (before, after) = (decoration(&mut random), decoration(&mut random));
        let exact = format!("type = \"{before}note{after}\"");
        let bounds = format!("type >= \"{before}note{after}\"");
        let wanted = passing(&kit, &exact)?;
        assert_eq!(wanted, ["a.md"], "{exact}");
        assert_eq!(passing(&kit, &bounds)?, wanted, "{bounds}");
        let mark = |draw: &mut Seeded| -> &str {
            marks.get(usize::try_from(draw.below(4)).unwrap_or(0)).copied().unwrap_or("")
        };
        let pattern = format!("type = {}note{}*", mark(&mut random), mark(&mut random));
        assert_eq!(passing(&kit, &pattern)?, wanted, "{pattern}");
    }
    Ok(())
}
