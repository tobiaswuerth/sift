use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::convert::{Format, format};
use sift_sync::folder::Folder;
use sift_sync::records::record;
use sift_sync::report::{Dropped, Skipped};
use sift_sync::source::{Listed, Source};
use sift_sync::sync;
use sift_testkit::kit::Kit;

use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_file_is_read_by_what_its_name_ends_in() {
    let formats = ["a.md", "b.MARKDOWN", "c.txt", "d.Text", "e.jsonl", "f.ndjson", "g.pdf", "none", "dir.md/x"];
    let expected = [
        Some(Format::Markdown),
        Some(Format::Markdown),
        Some(Format::Plain),
        Some(Format::Plain),
        Some(Format::Records),
        Some(Format::Records),
        None,
        None,
        None,
    ];
    assert_eq!(formats.map(format), expected);
}

#[test]
fn a_record_gives_its_id_title_and_text_by_field_name() {
    let read = |line: &str| {
        let read = record(line.as_bytes(), 9).map_err(|unread| format!("line 9 {unread}"));
        read.map(|record| (record.id, record.title, record.text))
    };
    let owned = |id: &str, title: &str, text: &str| Ok((id.to_owned(), title.to_owned(), text.to_owned()));
    assert_eq!(read(r#"{"id": "a", "title": "T", "text": "body", "content": "other"}"#), owned("a", "T", "body"));
    assert_eq!(read(r#"{"_id": 12, "subject": "S", "summary": "sum"}"#), owned("12", "S", "sum"));
    assert_eq!(read(r#"{"id": " ", "name": "N", "description": ["one", 2, "two"]}"#), owned("9", "N", "one\n\ntwo"));
    assert_eq!(
        read(r#"{"id": true, "text": "", "note": "short", "long": "the longest"}"#),
        owned("9", "", "the longest")
    );
    assert_eq!(read(r#"{"title": "only a title", "id": "x", "abstract": ""}"#), owned("x", "only a title", ""));
    assert_eq!(read(r#"{"description": [["one"], "two"]}"#), owned("9", "", "one\n\ntwo"));
    assert_eq!(read(r#"{"note": {"inner": ["the longest nested"]}}"#), owned("9", "", "the longest nested"));
    assert_eq!(read(r#"{"note": [true, null, 3, "longest"]}"#), owned("9", "", "longest"));
    assert_eq!(read(r#"{"text": [], "body": [1], "abstract": " "}"#), Err("line 9 has no text".to_owned()));
    assert_eq!(read("[]"), Err("line 9 is not a JSON object".to_owned()));
    assert!(read("{").is_err_and(|reason| reason.starts_with("line 9 is not JSON: ")));
}

#[test]
fn a_utf16_file_is_decoded_by_its_mark_and_other_bytes_fail_as_not_text() -> Tested {
    let root = tempfile::tempdir()?;
    let text = "granite \u{e4} utf16";
    fs::write(root.path().join("le.txt"), utf16_le(text))?;
    fs::write(root.path().join("be.md"), utf16_be("# granite be\n"))?;
    fs::write(root.path().join("bad.txt"), b"granite \xff broken")?;
    let kit = Kit::new()?;
    let source = Arc::new(Folder::new(root.path().to_owned()));
    let report = sync(&kit.pool, &kit.collection, source, plan(3, Duration::from_secs(60)))?;
    let reason = "is not text in UTF-8 or UTF-16: convert it to UTF-8";
    assert_eq!((report.added, report.failures), (2, 1));
    assert_eq!(report.failed, [Skipped { path: "bad.txt".to_owned(), reason: reason.to_owned() }]);
    let mut found = kit.found("granite")?;
    found.sort();
    assert_eq!(found, ["kit/be.md:1-1", "kit/le.txt:1-1"]);
    let read = kit.read("kit/le.txt:1-1", 4_000)?;
    assert_eq!(read.text, text);
    Ok(())
}

#[test]
fn records_written_in_utf16_are_read_as_those_in_utf8() -> Tested {
    let root = tempfile::tempdir()?;
    let padding = " ".repeat(1 << 20);
    let rows = |key: &str| {
        let row = |number: usize| format!("{{\"id\": \"{key}{number}\",{padding}\"text\": \"granite \u{e4} {key}\"}}");
        format!("{}\r\n{}\r\n", row(1), row(2))
    };
    let broken = utf16_le("{\"id\": \"x\", \"text\": \"granite\"}\n");
    fs::write(root.path().join("le.jsonl"), utf16_le(&rows("le")))?;
    fs::write(root.path().join("be.ndjson"), utf16_be(&rows("be")))?;
    fs::write(root.path().join("broken.jsonl"), broken.split_last().ok_or("a byte")?.1)?;
    let kit = Kit::new()?;
    let source = Arc::new(Folder::new(root.path().to_owned()));
    let report = sync(&kit.pool, &kit.collection, source, plan(3, Duration::from_secs(60)))?;
    let reason = "begins as a text in UTF-16 and is none: save it as UTF-8";
    assert_eq!(report.failed, [Skipped { path: "broken.jsonl".to_owned(), reason: reason.to_owned() }]);
    assert_eq!((report.added, report.failures), (4, 1));
    let mut found = kit.found("granite")?;
    found.sort();
    assert_eq!(
        found,
        ["kit/be.ndjson#be1:1-1", "kit/be.ndjson#be2:1-1", "kit/le.jsonl#le1:1-1", "kit/le.jsonl#le2:1-1"]
    );
    assert_eq!(kit.read("kit/le.jsonl#le2:1-1", 4_000)?.text, "granite \u{e4} le");
    Ok(())
}

#[test]
fn a_broken_line_that_begins_as_utf16_does_costs_no_other_record_of_its_file() -> Tested {
    let root = tempfile::tempdir()?;
    let padding = " ".repeat((1 << 20) - 100);
    let (first, last) = (format!(r#"{{"id": "a",{padding}"text": "granite"}}"#), r#"{"id": "c", "text": "granite"}"#);
    let broken = [b"\xFF\xFE".as_slice(), "x".repeat(200).as_bytes()].concat();
    let lines = [first.as_bytes(), &broken, last.as_bytes()];
    fs::write(root.path().join("rows.jsonl"), lines.join(b"\n".as_slice()))?;
    let kit = Kit::new()?;
    let source = Arc::new(Folder::new(root.path().to_owned()));
    let report = sync(&kit.pool, &kit.collection, source, plan(3, Duration::from_secs(60)))?;
    let reason = "line 2 is not JSON: expected value at line 1 column 1";
    assert_eq!(report.failed, [Skipped { path: "rows.jsonl".to_owned(), reason: reason.to_owned() }]);
    let mut found = kit.found("granite")?;
    found.sort();
    assert_eq!(found, ["kit/rows.jsonl#a:1-1", "kit/rows.jsonl#c:1-1"]);
    Ok(())
}

fn utf16_le(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

fn utf16_be(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFE, 0xFF];
    bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
    bytes
}

#[test]
fn a_sync_of_a_fixture_reports_what_it_could_not_keep() -> Tested {
    let root = tempfile::tempdir()?;
    let rows = concat!(
        r#"{"id":"r1","text":"big body","count":123456789012345678901234567890,"author":{"name":"Ada"},"tags":[["a","b"],"c"],"gone":null}"#,
        "\n",
        r#"{"id":"r2","text":"nested other","items":[{"sku":"x"},null],"blank":""}"#,
        "\n"
    );
    fs::write(root.path().join("rows.jsonl"), rows)?;
    fs::write(root.path().join("u16.txt"), utf16_le("granite utf16"))?;
    fs::write(root.path().join("bad.txt"), b"granite \xff broken")?;
    let kit = Kit::new()?;
    let source = Arc::new(Folder::new(root.path().to_owned()));
    let report = sync(&kit.pool, &kit.collection, source, plan(3, Duration::from_secs(60)))?;
    let reason = "is not text in UTF-8 or UTF-16: convert it to UTF-8";
    assert_eq!((report.added, report.failures, report.dropped), (3, 1, 3));
    assert_eq!(report.failed, [Skipped { path: "bad.txt".to_owned(), reason: reason.to_owned() }]);
    assert_eq!(report.dropped_fields, [Dropped { path: "rows.jsonl".to_owned(), field: "gone".to_owned() }]);
    assert_eq!(kit.found("granite")?, ["kit/u16.txt:1-1"]);
    Ok(())
}

#[test]
fn a_folder_lists_its_files_and_folders_and_reads_ranges() -> Tested {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join("sub/deeper"))?;
    fs::write(root.path().join("a.md"), b"0123456789")?;
    fs::write(root.path().join("sub/b.txt"), b"")?;
    let folder = Folder::new(root.path().to_owned());
    let top = folder.list("")?;
    assert_eq!(top.folders, ["sub"]);
    let listed: Vec<(&str, u64)> = top.files.iter().map(|file| (file.name.as_str(), file.size)).collect();
    assert_eq!(listed, [("a.md", 10)]);
    assert!(top.files.iter().all(|file| file.changed > 1_600_000_000_000_000_000));
    let sub = folder.list("sub")?;
    assert_eq!((sub.folders, sub.files.len()), (vec!["deeper".to_owned()], 1));
    assert_eq!(folder.list("absent").err(), Some(Failure::Missing(root.path().join("absent"))));
    assert_eq!(folder.read("a.md", 2, 5)?.bytes, b"23456");
    assert_eq!(folder.read("a.md", 8, 50)?.bytes, b"89");
    assert_eq!(folder.read("a.md", 50, 5)?.bytes, b"");
    assert_eq!(folder.read("absent.md", 0, 5).err(), Some(Failure::Missing(root.path().join("absent.md"))));
    assert!(matches!(folder.read("sub", 0, 5), Err(Failure::Refused { .. })));
    let entry = Listed { name: "a".to_owned(), size: 1, changed: 2 };
    assert_eq!(entry.clone(), entry);
    Ok(())
}

#[test]
fn a_read_of_a_folder_tells_the_stamp_the_file_has_then_which_its_listing_tells_too() -> Tested {
    let root = tempfile::tempdir()?;
    let path = root.path().join("a.md");
    fs::write(&path, b"an old barge")?;
    let folder = Folder::new(root.path().to_owned());
    let listed = || -> Result<Vec<Stamp>, Failure> {
        Ok(folder.list("")?.files.iter().map(|file| Stamp { size: file.size, changed: file.changed }).collect())
    };
    let old = folder.read("a.md", 0, 5)?.stamp;
    assert_eq!((old.size, listed()?), (12, vec![old]));
    let file = fs::File::options().append(true).open(&path)?;
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000))?;
    drop(file);
    let touched = Stamp { size: 12, changed: 1_700_000_000_000_000_000 };
    assert_eq!((folder.read("a.md", 12, 5)?.stamp, listed()?), (touched, vec![touched]));
    fs::write(&path, b"a new raft")?;
    let new = folder.read("a.md", 0, 5)?.stamp;
    assert_eq!((new.size, listed()?), (10, vec![new]));
    assert_ne!(new.changed, touched.changed);
    Ok(())
}

#[test]
fn a_read_of_a_folder_holds_no_more_than_the_bytes_it_returns() -> Tested {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("records.jsonl"), vec![b'x'; 10_000])?;
    let folder = Folder::new(root.path().to_owned());
    let held = |from: u64, most: u64| {
        folder.read("records.jsonl", from, most).map(|read| [read.bytes.len(), read.bytes.capacity()])
    };
    assert_eq!(held(100, 4_096)?, [4_096, 4_096]);
    assert_eq!(held(9_000, 4_096)?, [1_000, 1_000]);
    assert_eq!(held(0, 64 << 20)?, [10_000, 10_000]);
    assert_eq!(held(20_000, 4_096)?, [0, 0]);
    Ok(())
}

#[test]
fn markdown_with_unparseable_front_matter_is_indexed_and_reported_as_skipped_once() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("bad.md", "---\ntitle: [open\n---\nthe gull glides\n");
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures, report.skipped), (1, 0, 1));
    let skipped = report.skipped_files.first().ok_or("one skipped part")?;
    assert_eq!(skipped.path, "bad.md");
    assert!(skipped.reason.starts_with("its front matter is not YAML: "), "{}", skipped.reason);
    let found = kit.found("gull")?;
    assert_eq!(found, ["kit/bad.md:1-4"]);
    let again = kit.sync()?;
    assert_eq!((again.added, again.failures, again.skipped), (0, 0, 0));
    Ok(())
}

#[cfg(unix)]
fn linked(target: &std::path::Path, link: &std::path::Path) -> std::io::Result<bool> {
    std::os::unix::fs::symlink(target, link).map(|()| true)
}

#[cfg(windows)]
fn linked(target: &std::path::Path, link: &std::path::Path) -> std::io::Result<bool> {
    let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link).arg(target).output()?;
    Ok(made.status.success())
}

#[test]
fn a_link_is_not_followed() -> Tested {
    let root = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    fs::write(outside.path().join("secret.md"), b"outside the root")?;
    fs::write(root.path().join("inside.md"), b"inside")?;
    assert!(linked(outside.path(), &root.path().join("link"))?);
    let listing = Folder::new(root.path().to_owned()).list("")?;
    assert_eq!(listing.folders, Vec::<String>::new());
    assert_eq!(listing.files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["inside.md"]);
    Ok(())
}

#[cfg(unix)]
fn unnamed() -> std::ffi::OsString {
    std::os::unix::ffi::OsStringExt::from_vec(vec![b'f', 0xff, b'.', b'm', b'd'])
}

#[cfg(windows)]
fn unnamed() -> std::ffi::OsString {
    std::os::windows::ffi::OsStringExt::from_wide(&[0x66, 0xD800, 0x2E, 0x6D, 0x64])
}

#[test]
fn a_file_whose_name_is_not_unicode_is_named_as_failed_and_not_listed_under_a_lossy_name() -> Tested {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("ok.md"), b"a readable note")?;
    fs::write(root.path().join(unnamed()), b"unreachable")?;
    let kit = Kit::new()?;
    let source = Arc::new(Folder::new(root.path().to_owned()));
    let report = sync(&kit.pool, &kit.collection, source, plan(3, Duration::from_secs(60)))?;
    assert_eq!((report.added, report.failures), (1, 1));
    let reason = "has a name that is not Unicode: rename it";
    assert_eq!(report.failed, [Skipped { path: "f\u{fffd}.md".to_owned(), reason: reason.to_owned() }]);
    let listing = Folder::new(root.path().to_owned()).list("")?;
    assert_eq!(listing.files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["ok.md"]);
    Ok(())
}

#[test]
fn a_folder_is_present_when_it_is_a_folder_and_apart_when_it_does_not_overlap_the_stores() -> Tested {
    let root = tempfile::tempdir()?;
    let own = tempfile::tempdir()?;
    fs::write(root.path().join("a.md"), b"text")?;
    assert_eq!(Folder::present(root.path()), Ok(()));
    let refused = Folder::present(&root.path().join("a.md"));
    assert_eq!(
        refused,
        Err(Failure::Refused { path: root.path().join("a.md"), reason: "is a file, not a folder".to_owned() })
    );
    assert_eq!(Folder::present(&root.path().join("absent")), Err(Failure::Missing(root.path().join("absent"))));
    assert_eq!(Folder::apart(root.path(), own.path()), Ok(()));
    fs::create_dir(root.path().join("inside"))?;
    let overlap = Folder::apart(&root.path().join("inside"), root.path()).err().map(|failure| failure.to_string());
    assert!(overlap.is_some_and(|reason| reason.contains("overlaps sift's own folder")));
    let over = Folder::apart(root.path(), &root.path().join("inside")).err().map(|failure| failure.to_string());
    assert!(over.is_some_and(|reason| reason.contains("overlaps sift's own folder")));
    assert_eq!(
        Folder::apart(&root.path().join("absent"), own.path()),
        Err(Failure::Missing(root.path().join("absent")))
    );
    Ok(())
}

#[test]
fn a_folder_of_its_own_that_does_not_exist_yet_is_judged_by_where_it_will_lie() -> Tested {
    let root = tempfile::tempdir()?;
    let notes = root.path().join("notes");
    fs::create_dir(&notes)?;
    assert_eq!(Folder::apart(&notes, &root.path().join("home")), Ok(()));
    assert_eq!(Folder::apart(&notes, &root.path().join("later").join("home")), Ok(()));
    for own in [notes.join("home"), notes.join("later").join("home")] {
        let over = Folder::apart(&notes, &own).err().map(|failure| failure.to_string());
        assert!(over.is_some_and(|reason| reason.contains("overlaps sift's own folder")), "{}", own.display());
    }
    assert_eq!(Folder::apart(&notes, Path::new("")), Err(Failure::Missing(PathBuf::new())));
    Ok(())
}

#[test]
fn one_folder_is_the_same_however_it_is_written_and_a_missing_one_only_as_itself() -> Tested {
    let root = tempfile::tempdir()?;
    let notes = root.path().join("notes");
    fs::create_dir(&notes)?;
    let absent = root.path().join("absent");
    assert!(Folder::same(&notes, &notes.join("..").join("notes")));
    assert!(Folder::same(&absent, &absent));
    for (one, other) in [(&notes, root.path()), (&notes, absent.as_path()), (&absent, notes.as_path())] {
        assert!(!Folder::same(one, other), "{} {}", one.display(), other.display());
    }
    Ok(())
}
