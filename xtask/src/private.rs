use std::fs;
use std::path::Path;
use std::process::Command;

pub const PUBLIC: &[&str] = &["LICENSE"];
const LIST: &str = "info/private";
pub const MISSING: &str = "the git folder's info/private names no private words: write one per line there (names, \
                           addresses, folders of this machine); it is never tracked";
pub const LISTED: &str = "of the git folder's info/private: remove it";
pub const UNVERSIONED: &str = "the private-word check needs a git repository";

fn git(root: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).current_dir(root).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let Some(common) = git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"]) else {
        return vec![UNVERSIONED.to_owned()];
    };
    let list = Path::new(common.trim()).join(LIST);
    let words: Vec<String> = fs::read_to_string(&list)
        .unwrap_or_default()
        .lines()
        .map(|line| line.trim().to_lowercase())
        .filter(|line| !line.is_empty())
        .collect();
    if words.is_empty() {
        return vec![MISSING.to_owned()];
    }
    let listed = git(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).unwrap_or_default();
    let mut found = Vec::new();
    for path in listed.split('\0').filter(|path| !path.is_empty() && !PUBLIC.contains(path)) {
        let Ok(bytes) = fs::read(root.join(path)) else { continue };
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        for (number, _) in words.iter().enumerate().filter(|(_, word)| text.contains(word.as_str())) {
            found.push(format!("{path} holds private word {} {LISTED}", number + 1));
        }
    }
    found
}
