use sift_search::fields::fields;
use sift_testkit::kit::Kit;

use crate::field_filters::passing;
use crate::reading::io;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn filled(notes: &[(&str, &str)]) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (name, text) in notes {
        kit.tree.put(name, text);
    }
    kit.sync()?;
    Ok(kit)
}

#[test]
fn french_text_with_its_narrow_spaces_is_found_by_words_and_by_phrases() -> Tested {
    let kit = filled(&[
        ("a.txt", "Bonjour\u{202f}! \u{c7}a va\u{202f}?"),
        ("b.txt", "\u{ab}\u{202f}100\u{202f}km\u{202f}\u{bb}"),
    ])?;
    for asked in ["bonjour", "va", "\"\u{e7}a va\"", "\"bonjour \u{e7}a\""] {
        assert_eq!(kit.found(asked)?, ["kit/a.txt:1-1"], "{asked}");
    }
    for asked in ["km", "\"100 km\"", "\"100\u{202f}km\""] {
        assert_eq!(kit.found(asked)?, ["kit/b.txt:1-1"], "{asked}");
    }
    Ok(())
}

#[test]
fn a_name_in_underscores_is_found_and_left_out_by_the_name_alone() -> Tested {
    let kit = filled(&[("a.txt", "the call __init__ here"), ("b.txt", "the call alone")])?;
    assert_eq!(kit.found("init")?, ["kit/a.txt:1-1"]);
    assert_eq!(kit.found("__init__")?, ["kit/a.txt:1-1"]);
    assert_eq!(kit.found("call -init")?, ["kit/b.txt:1-1"]);
    assert_eq!(kit.found("\"call __init__ here\"")?, ["kit/a.txt:1-1"]);
    assert_eq!(kit.found("\"call init here\"")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_typographic_apostrophe_and_a_plain_one_are_one() -> Tested {
    let kit = filled(&[("a.txt", "don\u{2019}t panic"), ("b.txt", "don't panic"), ("c.txt", "we panic")])?;
    for asked in ["\"don't panic\"", "\"don\u{2019}t panic\""] {
        assert_eq!(kit.found(asked)?.len(), 2, "{asked}");
    }
    assert_eq!(kit.found("panic -don't")?, ["kit/c.txt:1-1"]);
    Ok(())
}

#[test]
fn a_field_is_met_by_its_value_whatever_marks_stand_in_it() -> Tested {
    let kit = filled(&[
        ("a.md", "---\nauthor: O\u{2019}Brien\n---\na gull"),
        ("b.md", "---\ntype: \"\\u200b note\"\n---\na gull"),
        ("c.md", "---\ntype: memo\n---\na gull"),
    ])?;
    assert_eq!(passing(&kit, "author = \"O'Brien\"")?, ["a.md"]);
    assert_eq!(passing(&kit, "author = O'Brien")?, ["a.md"]);
    assert_eq!(passing(&kit, "type = note")?, ["b.md"]);
    assert_eq!(passing(&kit, "type = \u{200b}note")?, ["b.md"]);
    Ok(())
}

fn common(kit: &Kit) -> Result<Vec<Vec<String>>, Box<dyn std::error::Error>> {
    let listed = fields(&kit.collection.snapshot(), io(kit), 10)?;
    Ok(listed.fields.into_iter().map(|field| field.common).collect())
}

#[test]
fn a_value_with_marks_around_it_is_listed_no_more_once_its_document_is_gone() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\ntype: \"\\u200b note\"\n---\na gull");
    for number in 0..40 {
        kit.tree.put(&format!("m{number:02}.md"), &format!("---\ntype: memo\n---\ntern {number}"));
    }
    kit.sync()?;
    assert_eq!(common(&kit)?, [["memo", "note"]]);
    kit.tree.remove("a.md");
    kit.sync()?;
    let dead: u32 = kit.collection.snapshot().parts().iter().map(|part| part.dead.count()).sum();
    assert_eq!(dead, 1);
    assert_eq!(common(&kit)?, [["memo"]]);
    Ok(())
}

#[test]
fn a_phrase_meets_no_part_of_a_word_in_a_heading_that_was_cut_short() -> Tested {
    let part = "k".repeat(204);
    let text = format!("# {}\n\n## Tides\n\n{}\n\n{part} beside tides", "k".repeat(1_000), "moor ".repeat(900));
    let kit = filled(&[("a.md", &text)])?;
    assert_eq!(kit.found(&format!("\"{part} beside\""))?.len(), 1);
    assert_eq!(kit.found(&format!("\"{part} tides\""))?, Vec::<String>::new());
    Ok(())
}
