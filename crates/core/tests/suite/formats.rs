use sift_core::formats::{Format, format};

fn formats(names: &[&str]) -> Vec<Option<Format>> {
    names.iter().map(|name| format(name)).collect()
}

#[test]
fn notes_data_and_sources_are_plain_text_in_any_case() {
    let read = formats(&["a.txt", "a.TXT", "b.csv", "c.Json", "d.py", "e.RS", "f.sql", "g.url", "h.tf"]);
    assert_eq!(read, vec![Some(Format::Plain); 9]);
}

#[test]
fn markdown_files_are_markdown_in_any_case() {
    assert_eq!(formats(&["a.md", "b.MD", "c.markdown", "d.Markdown"]), vec![Some(Format::Markdown); 4]);
}

#[test]
fn line_records_are_records_in_any_case() {
    assert_eq!(formats(&["a.jsonl", "b.NDJSON", "c.Jsonl"]), vec![Some(Format::Records); 3]);
}

#[test]
fn a_name_without_an_extension_or_with_an_unknown_one_has_no_format() {
    let read = formats(&["README", "a.", "a.docx", "a.png", "a.txt.bak", "archive.tar.gz", ""]);
    assert_eq!(read, vec![None; 7]);
}

#[test]
fn only_the_last_extension_counts() {
    assert_eq!(
        formats(&["a.md.txt", "a.txt.md", "a.png.jsonl"]),
        vec![Some(Format::Plain), Some(Format::Markdown), Some(Format::Records)]
    );
}
