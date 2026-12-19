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
    let cut = shaped(&kit, "kit/flat.txt", &needle, 5)?;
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
fn a_read_of_size_zero_or_one_gives_the_first_line_and_points_at_the_rest() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("three.txt", "alpha\nbeta\ngamma");
    kit.sync()?;
    for size in [0, 1, 5] {
        let lines = kit.read("kit/three.txt", size)?;
        assert_eq!((lines.at.as_str(), lines.text.as_str()), ("kit/three.txt:1-1", "alpha"), "size {size}");
        assert_eq!(lines.rest.as_deref(), Some("kit/three.txt:2-3"), "size {size}");
    }
    let two = kit.read("kit/three.txt:2-3", 6)?;
    assert_eq!((two.text.as_str(), two.rest.as_deref()), ("beta", Some("kit/three.txt:3-3")));
    let whole = kit.read("kit/three.txt", 17)?;
    assert_eq!((whole.text.as_str(), whole.rest), ("alpha\nbeta\ngamma", None));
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
