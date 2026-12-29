use std::path::Path;

use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::holds::{Holds, recounted};
use sift_store::manifest::{HeldLayer, Manifest, held_name};

const OPENINGS: usize = 3;

pub(crate) struct Losses<'a> {
    pub(crate) told: &'a mut Vec<Failure>,
    pub(crate) first: Option<Failure>,
}

pub(crate) fn holding(
    io: Io<'_>,
    folder: &Path,
    manifest: &mut Manifest,
    losses: Losses<'_>,
) -> Result<Holds, Failure> {
    let Losses { told, first: mut lost_now } = losses;
    let mut whole = true;
    loop {
        if let Some(failure) = lost_now.take() {
            let named = |held: &HeldLayer| Some(folder.join(held_name(held.layer.id)).as_path()) == failure.unusable();
            let Some(place) = manifest.holds.iter().position(named) else { return Err(failure) };
            manifest.holds.drain(..=place);
            (manifest.lacking, whole) = (true, false);
            told.push(failure);
        }
        let opened = looked(|| {
            let holds = Holds::open(io, folder, manifest, &Holds::default())?;
            if whole { Ok(holds) } else { recounted(io, holds) }
        });
        match opened {
            Ok(holds) => {
                holds.note(manifest);
                return Ok(holds);
            }
            Err(failure) => lost_now = Some(lost(failure)?),
        }
    }
}

pub(crate) fn looked<T>(open: impl Fn() -> Result<T, Failure>) -> Result<T, Failure> {
    let mut opened = open();
    for _ in 1..OPENINGS {
        if !matches!(opened, Err(Failure::Damaged(_))) {
            break;
        }
        opened = open();
    }
    opened
}

pub(crate) fn lost(failure: Failure) -> Result<Failure, Failure> {
    if failure.unusable().is_some() { Ok(failure) } else { Err(failure) }
}
