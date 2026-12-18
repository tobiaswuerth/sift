use std::fs;

use sift_store::failure::Failure;
use sift_sync::convert::{Format, format};
use sift_sync::folder::Folder;
use sift_sync::records::record;
use sift_sync::source::{Listed, Source};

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
    let read = |line: &str| record(line.as_bytes(), 9).map(|record| (record.id, record.title, record.text));
    let owned = |id: &str, title: &str, text: &str| Ok((id.to_owned(), title.to_owned(), text.to_owned()));
    assert_eq!(read(r#"{"id": "a", "title": "T", "text": "body", "content": "other"}"#), owned("a", "T", "body"));
    assert_eq!(read(r#"{"_id": 12, "subject": "S", "summary": "sum"}"#), owned("12", "S", "sum"));
    assert_eq!(read(r#"{"id": " ", "name": "N", "description": ["one", 2, "two"]}"#), owned("9", "N", "one\n\ntwo"));
    assert_eq!(
        read(r#"{"id": true, "text": "", "note": "short", "long": "the longest"}"#),
        owned("9", "", "the longest")
    );
    assert_eq!(read(r#"{"title": "only a title", "id": "x", "abstract": ""}"#), owned("x", "only a title", ""));
    assert_eq!(read(r#"{"text": [], "body": [1], "abstract": " "}"#), Err("line 9 has no text".to_owned()));
    assert_eq!(read("[]"), Err("line 9 is not a JSON object".to_owned()));
    assert!(read("{").is_err_and(|reason| reason.starts_with("line 9 is not JSON: ")));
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
    assert_eq!(folder.read("a.md", 2, 5)?, b"23456");
    assert_eq!(folder.read("a.md", 8, 50)?, b"89");
    assert_eq!(folder.read("a.md", 50, 5)?, b"");
    assert_eq!(folder.read("absent.md", 0, 5).err(), Some(Failure::Missing(root.path().join("absent.md"))));
    assert!(matches!(folder.read("sub", 0, 5), Err(Failure::Refused { .. })));
    assert_eq!(Listed { name: "a".to_owned(), size: 1, changed: 2 }.clone().size, 1);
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
