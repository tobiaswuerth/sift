use sift_sync::report::Dropped;

use crate::nested::{Tested, field, fields_of, inner, outer, pack, raw, rig};

fn dropped(path: &str, field: &str) -> Dropped {
    Dropped { path: path.to_owned(), field: field.to_owned() }
}

#[test]
fn a_notes_fields_that_are_not_held_are_counted_and_the_first_of_each_note_named() -> Tested {
    let (_, kit) = rig()?;
    let long = "a long summary ".repeat(20);
    let many: String = (0..66).map(|number| ["k", &number.to_string(), ": v\n"].concat()).collect();
    kit.tree.put("long.md", &format!("---\nkind: note\nsummary: {long}\ndue: null\n---\ngranite"));
    kit.tree.put("many.md", &format!("---\n{many}---\nbasalt"));
    kit.tree.put("plain.md", "---\nkind: note\n---\nquartz");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures, report.dropped), (3, 0, 3));
    assert_eq!(report.dropped_fields, [dropped("long.md", "summary"), dropped("many.md", "k64")]);
    assert_eq!(fields_of(&kit, "long.md")?, [field("kind", "note")]);
    Ok(())
}

#[test]
fn a_field_a_converter_gives_that_is_not_held_is_reported_with_its_document() -> Tested {
    let (fake, kit) = rig()?;
    let mut whole = outer("granite outer");
    whole.fields = vec![field("kind", "archive"), field("blank", " "), field("a=b", "c")];
    let mut first = inner("one.md", "basalt first");
    first.fields = vec![field("subject", &"s".repeat(201)), field("quoted", "\"Tide\"")];
    let second = raw("two.md", format!("---\nsummary: {}\n---\nquartz", "s".repeat(201)).as_bytes());
    pack(&fake, &kit, vec![whole, first, second]);
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures, report.dropped), (3, 0, 3));
    let named = [dropped("pack.aa", "a=b"), dropped("pack.aa#one.md", "subject"), dropped("pack.aa#two.md", "summary")];
    assert_eq!(report.dropped_fields, named);
    assert_eq!(fields_of(&kit, "pack.aa#one.md")?, [field("quoted", "\"Tide\"")]);
    Ok(())
}

#[test]
fn the_first_hundred_documents_with_a_field_that_is_not_held_are_named_and_all_are_counted() -> Tested {
    let (_, kit) = rig()?;
    let long = "a long summary ".repeat(20);
    let note =
        |number: usize| kit.tree.put(&format!("n{number:03}.md"), &format!("---\ndue: {long}\n---\ngranite {number}"));
    (0..150).for_each(note);
    let report = kit.sync()?;
    let named: Vec<Dropped> = (0..100).map(|number| dropped(&format!("n{number:03}.md"), "due")).collect();
    assert_eq!((report.added, report.dropped), (150, 150));
    assert_eq!(report.dropped_fields, named);
    Ok(())
}
