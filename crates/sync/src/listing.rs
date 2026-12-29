use std::sync::atomic::Ordering;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_sched::chain::Emit;

use crate::run::{Run, resend, send};
use crate::standing::fail_folder;
use crate::within::below;
use crate::work::{Word, Work};

const LEFT_BY_SYSTEMS: [&str; 4] = ["desktop.ini", "Thumbs.db", ".DS_Store", "autorun.inf"];
const MOST_NESTED: usize = 256;

fn depth(folder: &str) -> usize {
    folder.bytes().filter(|byte| *byte == b'/').count().saturating_add(usize::from(!folder.is_empty()))
}

fn left_by_the_system(name: &str) -> bool {
    LEFT_BY_SYSTEMS.iter().any(|left| left.eq_ignore_ascii_case(name))
}

pub(crate) fn list(run: &Run, start: String, emit: &mut Emit<Work>) {
    let mut waiting = vec![start];
    while let Some(folder) = waiting.pop() {
        if depth(&folder) > MOST_NESTED {
            run.fail(folder, format!("is nested deeper than {MOST_NESTED} folders: flatten it"));
            continue;
        }
        if !locked(&run.folders).insert(ContentHash::of(folder.as_bytes()).short()) {
            continue;
        }
        let listing = match run.source.list(&folder) {
            Ok(listing) => listing,
            Err(failure) => {
                fail_folder(run, folder, &failure);
                continue;
            }
        };
        for name in &listing.unnamed {
            run.fail(below(&folder, name), "has a name that is not Unicode: rename it".to_owned());
        }
        for sub in listing.folders.iter().map(|name| below(&folder, name)) {
            if emit.crowded() {
                waiting.push(sub);
            } else {
                resend(run, emit, Word::Folder(sub), 1);
            }
        }
        if !listing.files.is_empty() {
            let own = listing.files.iter().any(|file| !left_by_the_system(&file.name));
            run.counts.met.fetch_add(u64::from(own), Ordering::Relaxed);
            send(run, emit, Word::Listed { folder, files: listing.files }, 1);
        }
    }
}
