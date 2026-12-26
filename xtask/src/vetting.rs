use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::files::walked;
use crate::processes::ran;

const AUDITED: &str = "supply-chain";
pub const AUDITS_COPY: &str = "target/vet-store";
pub const COPIED: &str = "cargo vet read a copy of the audits, target/vet-store: mend the file of that name in \
                          supply-chain/";

fn copy(root: &Path) -> io::Result<()> {
    let place = root.join(AUDITS_COPY);
    match fs::remove_dir_all(&place) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    for path in walked(root, AUDITED)? {
        let file = place.join(path.trim_start_matches(AUDITED).trim_start_matches('/'));
        fs::create_dir_all(file.parent().unwrap_or(&place))?;
        fs::write(file, fs::read(root.join(&path))?)?;
    }
    Ok(())
}

pub fn vetted(command: &mut Command, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
    if let Err(error) = copy(root) {
        say(&format!("the audits under {AUDITED} cannot be copied: {error}"));
        return false;
    }
    let passed = ran(command, root, limit, say);
    if !passed {
        say(COPIED);
    }
    passed
}
