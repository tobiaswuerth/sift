use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crate::files::{OWN_IGNORES, git};
use crate::ledger::{self, ATTACKS, Column};
use crate::proof::{LEDGER, named, recorded, surveyed, tell, within};
use crate::tries::readable;

const NAMELESS: &str = "say who attacked: `cargo xtask attest PACKAGE BY COMMIT`";
const CONTROLLED: &str = "the name of who attacked holds a line end, a tab or another control character: write it as \
                          plain text on one line";
pub const CHANGED_SINCE: &str = "changed since the attack, which therefore does not cover the package as it stands: \
                                 attest in a checkout of the commit that was attacked, before its mends, or have the \
                                 package attacked again";

pub struct Attack<'a> {
    pub package: &'a str,
    pub by: &'a str,
    pub commit: &'a str,
}

struct Compared {
    commit: String,
    changed: Vec<String>,
}

fn compared(root: &Path, attack: &Attack<'_>) -> io::Result<Compared> {
    let named = format!("{}^{{commit}}", attack.commit);
    let commit = git(root, &["rev-parse", "--verify", &named])?.trim().to_owned();
    let differing = git(root, &["diff", "--name-only", &commit, "--", attack.package])?;
    let fresh = git(root, &["ls-files", "--others", OWN_IGNORES, "--", attack.package])?;
    Ok(Compared { changed: differing.lines().chain(fresh.lines()).map(str::to_owned).collect(), commit })
}

fn as_attacked(root: &Path, attack: &Attack<'_>, say: &mut dyn FnMut(&str)) -> Option<String> {
    match compared(root, attack) {
        Ok(Compared { commit, changed }) => {
            tell(changed.iter().map(String::as_str), CHANGED_SINCE, say);
            changed.is_empty().then_some(commit)
        }
        Err(error) => {
            say(&format!("{} cannot be compared with the commit that was attacked: {error}", attack.package));
            None
        }
    }
}

pub fn attest(root: &Path, attack: &Attack<'_>, say: &mut dyn FnMut(&str)) -> bool {
    let Attack { package, by, .. } = attack;
    if by.trim().is_empty() {
        say(NAMELESS);
        return false;
    }
    if by.contains(char::is_control) {
        say(CONTROLLED);
        return false;
    }
    let Some(known) = surveyed(root, say).map(|known| within(known, &[*package])) else { return false };
    let all = named(&known, package, say);
    let Some(commit) = Some(&all).filter(|all| !all.is_empty()).and_then(|_| as_attacked(root, attack, say)) else {
        return false;
    };
    if readable(ledger::read(root, package), LEDGER, say).is_none() {
        return false;
    }
    let mut log = match fs::OpenOptions::new().create(true).append(true).open(root.join(ATTACKS)) {
        Ok(log) => log,
        Err(error) => return recorded(&Err(error), ATTACKS, say),
    };
    if !recorded(&ledger::settle(root, &known, &all, Column::Attack), LEDGER, say) {
        return false;
    }
    let noted = writeln!(log, "{package}: {} functions, attacked by {by} at {commit}", all.len());
    recorded(&noted, ATTACKS, say)
}
