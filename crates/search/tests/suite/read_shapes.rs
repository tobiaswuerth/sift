use std::time::Duration;

use sift_core::time::Deadline;
use sift_search::answer::{Lines, Refusal};
use sift_search::read::{Excerpt, View, read};
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

const DOC: &str =
    "# Top\n\nintro text\n\n## Alpha\n\nalpha body\n\n### Deep\n\ndeep body\n\n## Beta\n\nbeta Caf\u{e9} body\n";

fn kit() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("n.md", DOC);
    kit.tree.put("flat.txt", "one\ntwo needle\nthree\nNEEDLE four\nfive");
    kit.sync()?;
    Ok(kit)
}

fn shaped(kit: &Kit, pointer: &str, shape: &View, size: usize) -> Result<Lines, Refusal> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    read(&kit.scopes(), pointer, Excerpt { shape, size, fields: &[] }, deadline)
}

fn lines(kit: &Kit, pointer: &str, shape: &View, size: usize) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    Ok(shaped(kit, pointer, shape, size)?.text.lines().map(str::to_owned).collect())
}

#[test]
fn an_outline_lists_each_heading_with_the_lines_of_its_section() -> Tested {
    let kit = kit()?;
    let found = lines(&kit, "kit/n.md", &View::Outline, 100_000)?;
    assert_eq!(found, ["1-15 # Top", "5-12 ## Alpha", "9-12 ### Deep", "13-15 ## Beta"]);
    Ok(())
}

#[test]
fn an_outline_is_restricted_to_the_lines_of_the_pointer() -> Tested {
    let kit = kit()?;
    assert_eq!(lines(&kit, "kit/n.md:5-12", &View::Outline, 100_000)?, ["5-12 ## Alpha", "9-12 ### Deep"]);
    assert_eq!(lines(&kit, "kit/n.md:9-9", &View::Outline, 100_000)?, ["9-12 ### Deep"]);
    assert_eq!(lines(&kit, "kit/n.md:2-4", &View::Outline, 100_000)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_document_without_headings_has_an_empty_outline() -> Tested {
    let kit = kit()?;
    let answer = shaped(&kit, "kit/flat.txt", &View::Outline, 100_000)?;
    assert_eq!((answer.text.as_str(), answer.rest), ("", None));
    Ok(())
}

#[test]
fn find_lists_numbered_lines_holding_the_text_ignoring_case_and_accents() -> Tested {
    let kit = kit()?;
    let needle = View::Find("needle".to_owned());
    assert_eq!(lines(&kit, "kit/flat.txt", &needle, 100_000)?, ["2: two needle", "4: NEEDLE four"]);
    let accent = View::Find("CAFE".to_owned());
    assert_eq!(lines(&kit, "kit/n.md", &accent, 100_000)?, ["15: beta Caf\u{e9} body"]);
    let none = View::Find("absent".to_owned());
    assert_eq!(shaped(&kit, "kit/flat.txt", &none, 100_000)?.text, "");
    Ok(())
}

#[test]
fn find_looks_only_at_the_lines_of_the_pointer() -> Tested {
    let kit = kit()?;
    let needle = View::Find("needle".to_owned());
    assert_eq!(lines(&kit, "kit/flat.txt:3-5", &needle, 100_000)?, ["4: NEEDLE four"]);
    Ok(())
}

#[test]
fn find_with_empty_text_is_refused() -> Tested {
    let kit = kit()?;
    for text in ["", "   "] {
        let refused = shaped(&kit, "kit/flat.txt", &View::Find(text.to_owned()), 100_000);
        let expected = Refusal::Request("`find` holds no text: give the text to find".to_owned());
        assert_eq!(refused.err(), Some(expected), "{text:?}");
    }
    Ok(())
}

#[test]
fn a_cut_find_points_at_the_lines_it_did_not_cover() -> Tested {
    let kit = kit()?;
    let needle = View::Find("needle".to_owned());
    let cut = shaped(&kit, "kit/flat.txt", &needle, 13)?;
    assert_eq!(cut.text, "2: two needle");
    assert_eq!(cut.at, "kit/flat.txt:1-2");
    assert_eq!(cut.rest.as_deref(), Some("kit/flat.txt:4-5"));
    let rest = shaped(&kit, cut.rest.as_deref().unwrap_or_default(), &needle, 100_000)?;
    assert_eq!(rest.text, "4: NEEDLE four");
    assert_eq!(rest.rest, None);
    Ok(())
}

#[test]
fn a_cut_outline_points_at_the_lines_it_did_not_cover() -> Tested {
    let kit = kit()?;
    let cut = shaped(&kit, "kit/n.md", &View::Outline, 12)?;
    assert_eq!(cut.text, "1-15 # Top");
    assert_eq!(cut.rest.as_deref(), Some("kit/n.md:5-15"));
    let next = shaped(&kit, "kit/n.md:5-15", &View::Outline, 100_000)?;
    assert_eq!(next.text.lines().collect::<Vec<_>>(), ["5-12 ## Alpha", "9-12 ### Deep", "13-15 ## Beta"]);
    Ok(())
}

#[test]
fn a_shape_still_refuses_what_a_read_of_lines_refuses() -> Tested {
    let kit = kit()?;
    for shape in [View::Outline, View::Find("a".to_owned())] {
        assert!(matches!(shaped(&kit, "kit/missing.md", &shape, 10), Err(Refusal::Unknown(_))));
        assert!(matches!(shaped(&kit, "nonsense", &shape, 10), Err(Refusal::Pointer(_))));
    }
    Ok(())
}

#[test]
fn a_read_gives_the_lines_that_fit_the_size_to_the_byte_and_points_at_the_rest() -> Tested {
    let kit = Kit::new()?;
    let long = "delta ".repeat(10);
    let all = format!("alpha\nbeta\ngamma\n{}", long.trim_end());
    kit.tree.put("four.txt", &all);
    kit.sync()?;
    let some = "alpha\nbeta\ngamma";
    for (size, text, last) in [
        (5, "alpha", 1),
        (41, "alpha", 1),
        (42, "alpha\nbeta", 2),
        (47, "alpha\nbeta", 2),
        (48, some, 3),
        (91, some, 3),
    ] {
        let lines = kit.read("kit/four.txt", size)?;
        assert_eq!((lines.at, lines.text), (format!("kit/four.txt:1-{last}"), text.to_owned()), "size {size}");
        assert_eq!((lines.rest, lines.note), (Some(format!("kit/four.txt:{}-4", last + 1)), None), "size {size}");
    }
    let found = shaped(&kit, "kit/four.txt", &View::Find("beta".to_owned()), 24)?;
    assert_eq!((found.at.as_str(), found.text.as_str(), found.rest), ("kit/four.txt:1-4", "2: beta", None));
    let whole = kit.read("kit/four.txt", 92)?;
    assert_eq!((whole.text, whole.rest, whole.note), (all, None, None));
    Ok(())
}

#[test]
fn a_line_longer_than_the_size_is_cut_on_a_letter_and_the_answer_says_how_much_it_holds() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("long.txt", &format!("{}\nbeta", "\u{e9}".repeat(50)));
    kit.sync()?;
    let said = "line 1 is cut at the size: the line holds 100 bytes";
    for (size, kept) in [(0, 0), (1, 0), (2, 1), (41, 20), (120, 32)] {
        let cut = kit.read("kit/long.txt", size)?;
        assert_eq!((cut.at.as_str(), cut.text), ("kit/long.txt:1-1", "\u{e9}".repeat(kept)), "size {size}");
        assert_eq!((cut.rest.as_deref(), cut.note.as_deref()), (Some("kit/long.txt:2-2"), Some(said)), "size {size}");
    }
    assert_eq!(kit.read("kit/long.txt", 121)?.note, None);
    kit.tree.put("wide.txt", &"a".repeat(200));
    kit.sync()?;
    for (size, kept) in [(63, 63), (64, 64), (65, 64), (300, 200)] {
        assert_eq!(kit.read("kit/wide.txt", size)?.text.len(), kept, "size {size}");
    }
    let alone = kit.read("kit/long.txt:1-1", 115)?;
    assert_eq!((alone.text.len(), alone.rest, alone.note.as_deref()), (64, None, Some(said)));
    assert_eq!(kit.read("kit/long.txt:1-1", 116)?.note, None);
    let found = shaped(&kit, "kit/long.txt", &View::Find("\u{e9}".to_owned()), 41)?;
    assert_eq!((found.text.len(), found.note.as_deref()), (41, Some(said)));
    Ok(())
}

#[test]
fn a_read_of_many_empty_lines_at_a_small_size_points_at_the_rest() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("gaps.txt", &format!("a{}b", "\n".repeat(40)));
    kit.sync()?;
    let some = kit.read("kit/gaps.txt", 38)?;
    assert_eq!((some.text.as_str(), some.rest.as_deref()), ("a\n\n\n\n", Some("kit/gaps.txt:6-41")));
    Ok(())
}

#[test]
fn a_pointer_finds_a_document_whose_name_is_written_in_the_other_unicode_form() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("cafe\u{301}.md", "decomposed name");
    kit.tree.put("th\u{e9}.md", "composed name");
    kit.sync()?;
    let decomposed = kit.read("kit/caf\u{e9}.md", 100)?;
    assert_eq!((decomposed.at.as_str(), decomposed.text.as_str()), ("kit/cafe\u{301}.md:1-1", "decomposed name"));
    assert_eq!(kit.read("kit/the\u{301}.md", 100)?.text, "composed name");
    Ok(())
}

#[test]
fn a_document_the_last_sync_could_not_read_is_refused_with_why() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("huge.md", &"x".repeat((64 << 20) + 1));
    kit.sync()?;
    let refused = kit.read("kit/huge.md", 100).err().map_or_else(String::new, |refusal| refusal.to_string());
    assert_eq!(refused, "`kit/huge.md` could not be read at the last sync: is larger than 64 MiB: split the file");
    Ok(())
}
