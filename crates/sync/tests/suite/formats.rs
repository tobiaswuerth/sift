use sift_sync::convert::{Format, format};
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn every_family_of_text_is_read_by_its_extension_in_any_case() {
    let names = [
        "notes.md",
        "NOTES.Markdown",
        "rows.jsonl",
        "ROWS.NDJSON",
        "a.txt",
        "b.TEXT",
        "c.rst",
        "d.tex",
        "e.url",
        "f.csv",
        "g.TSV",
        "h.json",
        "i.xml",
        "j.yml",
        "k.yaml",
        "l.toml",
        "m.ini",
        "n.cfg",
        "o.conf",
        "p.properties",
        "q.sql",
        "r.py",
        "s.RS",
        "t.tsx",
        "u.ps1",
        "v.scss",
        "w.tf",
    ];
    let markdown = [Some(Format::Markdown); 2];
    let records = [Some(Format::Records); 2];
    let plain = [Some(Format::Plain); 23];
    assert_eq!(names.map(format), [markdown.as_slice(), records.as_slice(), plain.as_slice()].concat().as_slice());
}

#[test]
fn a_name_without_a_known_extension_has_no_format() {
    let names = ["lighthouse", "ferry.pdf", "ferry.", ".py.bak", "dir.py/ferry", "ferry.pyc"];
    assert_eq!(names.map(format), [None; 6]);
}

#[test]
fn a_source_file_and_a_data_file_are_added_and_read_back_with_their_lines_unchanged() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("ferry.py", "def moor():\n    return 'lantern'\n");
    kit.tree.put("tides.csv", "harbour,height\nnorth quay,4\n");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (2, 0));
    assert_eq!(kit.found("lantern")?, ["kit/ferry.py:1-2"]);
    assert_eq!(kit.found("quay")?, ["kit/tides.csv:1-2"]);
    assert_eq!(kit.read("kit/ferry.py:1-2", 4_000)?.text, "def moor():\n    return 'lantern'");
    assert_eq!(kit.read("kit/tides.csv:1-2", 4_000)?.text, "harbour,height\nnorth quay,4");
    Ok(())
}
