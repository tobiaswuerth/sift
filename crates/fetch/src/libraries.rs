use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_model::libraries::{Library, ModelRoute, Needed, folder};
use sift_model::package::Trust;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::lock::Lock;

use crate::digest::Digesting;
use crate::fetch::{LOCK_SUFFIX, Load, LoadFile, STAGING};
use crate::progress::LoadTally;
use crate::staged::{PinnedFile, Staging, measured, owed, pieces, suffixed};
use crate::transport::Slice;
use crate::unfetched::{Marred, Unfetched};
use crate::unpacked::Unpacking;

const PACKED: &str = ".packed";
const NO_FOLDERS_MARK: char = '.';
const RUNTIME: &str = "ONNX Runtime";

pub struct RouteLibraries<'a> {
    label: String,
    folder: String,
    needed: &'a [Needed],
}

#[must_use]
pub fn labelled(route: &str) -> String {
    if route == ModelRoute::Cpu.word() { RUNTIME.to_owned() } else { format!("the libraries of {route}") }
}

impl<'a> RouteLibraries<'a> {
    #[must_use]
    pub fn new(route: ModelRoute, needed: &'a [Needed]) -> Self {
        Self { label: labelled(route.word()), folder: folder(route, needed), needed }
    }

    pub fn lies(
        &self,
        files: &dyn Files,
        runtimes: &Path,
        trust: Trust<'_>,
        deadline: Deadline,
    ) -> Result<bool, Unfetched> {
        let place = runtimes.join(&self.folder);
        if matches!(trust, Trust::Contents) {
            return self.whole(files, &place, deadline);
        }
        for Needed { library, .. } in self.needed {
            if measured(files, &place.join(library.name))? != Some(library.length) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn give_up(files: &dyn Files, place: &Path) -> Result<(), Failure> {
    match Lock::file(&suffixed(place, LOCK_SUFFIX)) {
        Ok(_held) => files.erase(place),
        Err(Failure::Owned(_)) => Ok(()),
        Err(failure) => Err(failure),
    }
}

pub fn sweep(files: &dyn Files, shelf: &Path, kept: &[String]) -> Result<(), Unfetched> {
    let stale = |name: &String| !name.contains(NO_FOLDERS_MARK) && !kept.contains(name);
    let staging = shelf.join(STAGING);
    let made = |name: &String| name.split_once('-').is_some_and(|(_, hash)| ContentHash::parsed(hash).is_some());
    let shelved = files.list(shelf)?.into_iter().filter(stale).filter(made).map(|name| files.erase(&shelf.join(name)));
    let staged = files.list(&staging)?.into_iter().filter(stale).map(|name| give_up(files, &staging.join(name)));
    let left: Vec<Failure> = shelved.chain(staged).filter_map(Result::err).collect();
    left.into_iter().next().map_or(Ok(()), |failure| Err(failure.into()))
}

const fn wanted(needed: &Needed) -> PinnedFile<'_> {
    let Needed { address, whole, library } = needed;
    let slice = Some(Slice { first: library.first, whole: *whole });
    PinnedFile { name: library.name, address, slice, length: library.packed, hash: None }
}

fn clear(files: &dyn Files, place: &Path) -> Result<(), Failure> {
    if measured(files, place)?.is_some() { files.remove(place) } else { Ok(()) }
}

fn sound(files: &dyn Files, place: &Path, library: &Library, within: &dyn Fn() -> Deadline) -> Result<bool, Failure> {
    if measured(files, place)? != Some(library.length) {
        return Ok(false);
    }
    let mut digesting = Digesting::default();
    pieces(files, place, within, &mut |piece| {
        digesting.add(piece);
        Ok(())
    })?;
    Ok(digesting.fits(library.digest))
}

fn unpack(staging: &Staging<'_>, packed: &Path, place: &Path, library: &Library) -> Result<(), Unfetched> {
    let mut unpacking = Unpacking::begin(library.packing, library.length);
    let mut digesting = Digesting::default();
    let mut draft = staging.files.create(place)?;
    pieces(staging.files, packed, &|| staging.deadline(), &mut |piece| {
        unpacking.unpack(piece, &mut |unpacked| {
            digesting.add(unpacked);
            draft.append(unpacked)
        })
    })?;
    draft.seal()?;
    let unfit = (!digesting.fits(library.digest)).then_some(Marred::Mismatched);
    let flaw = unpacking.flawed().or(unfit);
    if flaw.is_some() {
        staging.files.remove(place)?;
    }
    staging.files.remove(packed)?;
    flaw.map_or(Ok(()), |how| Err(Unfetched::Marred { file: library.name.to_owned(), how }))
}

impl Load for RouteLibraries<'_> {
    fn label(&self) -> &str {
        &self.label
    }

    fn folder(&self) -> &str {
        &self.folder
    }

    fn whole(&self, files: &dyn Files, place: &Path, deadline: Deadline) -> Result<bool, Unfetched> {
        for Needed { library, .. } in self.needed {
            if !sound(files, &place.join(library.name), library, &|| deadline)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn room(&self, files: &dyn Files, stage: &Path) -> Result<u64, Unfetched> {
        let mut room = 0_u64;
        for Needed { library, .. } in self.needed {
            let place = stage.join(library.name);
            let left = measured(files, &place)?.unwrap_or(0);
            if left != library.length {
                let unpacked = library.length.saturating_sub(left);
                let packed = owed(files, &suffixed(&place, PACKED), library.packed)?;
                room = room.saturating_add(unpacked).saturating_add(packed);
            }
        }
        Ok(room)
    }

    fn shares(&self) -> Vec<Box<dyn LoadFile + '_>> {
        self.needed.iter().map(|needed| -> Box<dyn LoadFile> { Box::new(*needed) }).collect()
    }
}

impl LoadFile for Needed {
    fn address(&self) -> &str {
        self.address
    }

    fn arriving(&self) -> u64 {
        self.library.packed
    }

    fn name(&self) -> &str {
        self.library.name
    }

    fn stage(&self, staging: &Staging<'_>, place: &Path, tally: &LoadTally<'_>) -> Result<(), Unfetched> {
        let packed = suffixed(place, PACKED);
        if sound(staging.files, place, &self.library, &|| staging.deadline())? {
            tally.hold(self.library.packed);
            return Ok(clear(staging.files, &packed)?);
        }
        clear(staging.files, place)?;
        staging.stage(&packed, &wanted(self), tally)?;
        unpack(staging, &packed, place, &self.library)
    }
}
