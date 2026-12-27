use std::io;
use std::path::Path;

use crate::files::git_fed;

const TAG: &str = "tag";
const COMMIT: &str = "commit";
const MOST_TAGS: usize = 8;
const UNLIKE_AN_OBJECT: &str = "was not shown by git as an object";

pub struct Tip {
    pub tagged: bool,
    pub commit: Option<String>,
}

pub struct TagChain {
    pub texts: Vec<Vec<u8>>,
    pub next: Option<String>,
}

impl TagChain {
    #[must_use]
    pub const fn followed(&self) -> bool {
        self.next.is_none()
    }
}

fn field(line: &str, at: usize) -> &str {
    line.split(' ').nth(at).unwrap_or_default()
}

pub fn tips(root: &Path, hashes: &[&str]) -> io::Result<Vec<Tip>> {
    let asked: Vec<String> = hashes.iter().map(|hash| format!("{hash}\n{hash}^{{}}\n")).collect();
    let told = git_fed(root, &["cat-file", "--batch-check"], &asked.concat())?;
    let told = String::from_utf8_lossy(&told);
    let mut lines = told.lines();
    let tip = |_: &&str| {
        let (own, behind) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
        let commit = (field(behind, 1) == COMMIT).then(|| field(behind, 0).to_owned());
        Tip { tagged: field(own, 1) == TAG, commit }
    };
    Ok(hashes.iter().map(tip).collect())
}

fn behind(text: &[u8]) -> Option<String> {
    let mut lines = text.split(|byte| *byte == b'\n');
    let object = lines.next()?.strip_prefix(b"object ")?;
    let kind = lines.next()?.strip_prefix(b"type ")?;
    (kind == TAG.as_bytes()).then(|| String::from_utf8_lossy(object).into_owned())
}

fn contents(root: &Path, hashes: &str) -> io::Result<Vec<Vec<u8>>> {
    let told = git_fed(root, &["cat-file", "--batch"], hashes)?;
    let mut found = Vec::new();
    let mut rest = told.as_slice();
    while !rest.is_empty() {
        let head = rest.split(|byte| *byte == b'\n').next().unwrap_or_default();
        let named = String::from_utf8_lossy(head);
        let unlike = |_| io::Error::other(format!("{named} {UNLIKE_AN_OBJECT}"));
        let size: usize = field(&named, 2).parse().map_err(unlike)?;
        let since = head.len().saturating_add(1);
        let until = since.saturating_add(size);
        found.push(rest.get(since..until).unwrap_or_default().to_vec());
        rest = rest.get(until.saturating_add(1)..).unwrap_or_default();
    }
    Ok(found)
}

pub fn chains(root: &Path, tags: &[&str]) -> io::Result<Vec<TagChain>> {
    let mut found: Vec<TagChain> =
        tags.iter().map(|tag| TagChain { texts: Vec::new(), next: Some((*tag).to_owned()) }).collect();
    for _ in 0..MOST_TAGS {
        let asked: Vec<String> = found.iter().filter_map(|chain| Some(format!("{}\n", chain.next.as_ref()?))).collect();
        if asked.is_empty() {
            break;
        }
        let going = found.iter_mut().filter(|chain| chain.next.is_some());
        for (chain, text) in going.zip(contents(root, &asked.concat())?) {
            chain.next = behind(&text);
            chain.texts.push(text);
        }
    }
    Ok(found)
}
