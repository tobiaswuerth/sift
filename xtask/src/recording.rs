use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::time::Duration;

use crate::credits::{Credit, credit};
use crate::guard_folder::GuardFolder;
use crate::holds::whole;
use crate::looks::PROOF;
use crate::notes::{Caller, Note};
use crate::states::{Ground, Look, changes, key, taken as looked};
use crate::turns::{Clock, GLANCE, Wall};

const BUILT: &str = "target";
const RECORDING_LOCK: &str = "recording.lock";
pub const RECORDING_ELSEWHERE: &str = "another command records in this checkout: run this one again when it has ended";
pub const UNCREDITED: &str = "what this command recorded could not be noted as the reviewer's, so a sub-agent that \
                              works beside it may be blamed for it";
pub const RECORDING_PATIENCE: Duration = Duration::from_mins(10);

fn taken(root: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(root.join(BUILT))?;
    whole(&root.join(BUILT).join(RECORDING_LOCK))
}

pub fn alone(root: &Path, say: &mut dyn FnMut(&str), act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> bool {
    held(root, taken(root), say, act)
}

pub fn patient(root: &Path, clock: &dyn Clock, say: &mut dyn FnMut(&str), act: impl FnOnce() -> bool) -> bool {
    let since = clock.now();
    let mut lock = taken(root);
    while matches!(lock, Ok(None)) && clock.now().saturating_sub(since) < RECORDING_PATIENCE {
        clock.rest(GLANCE);
        lock = taken(root);
    }
    held(root, lock, say, |_| act())
}

fn proof(root: &Path) -> io::Result<Look> {
    let ground = Ground { top: root.to_path_buf(), watched: vec![PROOF.to_owned()] };
    looked(&[ground], &Look::new()).map(|taken| taken.look)
}

fn owned(root: &Path, say: &mut dyn FnMut(&str), act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> bool {
    let Some(folder) = GuardFolder::of(root).ok().filter(GuardFolder::stands) else { return act(say) };
    let id = format!("recording in {}", key(root));
    let note = Note { folder: &folder, caller: Caller::Reviewer, id: &id };
    let begun = proof(root).and_then(|before| note.write(&before, &Wall).map(|()| before));
    let green = act(say);
    let own = begun.and_then(|before| {
        let credits = changes(&before, &proof(root)?).into_iter().map(Credit::from).collect();
        folder.alone(&Wall, || credit(&folder, credits))?;
        note.remove()
    });
    if let Err(error) = own {
        say(&format!("{UNCREDITED}: {error}"));
    }
    green
}

fn held(
    root: &Path,
    lock: io::Result<Option<File>>,
    say: &mut dyn FnMut(&str),
    act: impl FnOnce(&mut dyn FnMut(&str)) -> bool,
) -> bool {
    match lock {
        Ok(Some(lock)) => {
            let green = owned(root, say, act);
            drop(lock);
            green
        }
        Ok(None) => {
            say(RECORDING_ELSEWHERE);
            false
        }
        Err(error) => {
            say(&format!("the checkout cannot be held for recording: {error}"));
            false
        }
    }
}
