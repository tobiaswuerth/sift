use std::path::{Path, PathBuf};

use sift_core::time::Deadline;
use sift_model::libraries::{Library, ModelRoute, Needed, folder};
use sift_model::package::Trust;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::lock::Lock;

use crate::digest::Digesting;
use crate::fetch::{LOCK_SUFFIX, Load, LoadFile, STAGING};
use crate::progress::LoadTally;
use crate::staged::{PinnedFile, Staging, owed, pieces};
use crate::transport::Slice;
use crate::unfetched::{Marred, Unfetched};
use crate::unpacked::Unpacking;

const PACKED: &str = ".packed";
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
        trust: Trust,
        deadline: Deadline,
    ) -> Result<bool, Unfetched> {
        let place = runtimes.join(&self.folder);
        if trust == Trust::Contents {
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

pub fn sweep(files: &dyn Files, shelf: &Path, kept: &[String]) -> Result<(), Unfetched> {
    let stale = |name: &String| name != STAGING && !name.ends_with(LOCK_SUFFIX) && !kept.contains(name);
    for name in files.list(shelf)?.iter().filter(|name| stale(name)) {
        files.erase(&shelf.join(name))?;
    }
    let staging = shelf.join(STAGING);
    for name in files.list(&staging)?.iter().filter(|name| stale(name)) {
        match Lock::file(&staging.join(format!("{name}{LOCK_SUFFIX}"))) {
            Ok(_held) => files.erase(&staging.join(name))?,
            Err(Failure::Owned(_)) => {}
            Err(failure) => return Err(failure.into()),
        }
    }
    Ok(())
}

fn packed_beside(place: &Path) -> PathBuf {
    let mut name = place.as_os_str().to_owned();
    name.push(PACKED);
    PathBuf::from(name)
}

const fn wanted(needed: &Needed) -> PinnedFile<'_> {
    let Needed { address, whole, library } = needed;
    let slice = Some(Slice { first: library.first, whole: *whole });
    PinnedFile { name: library.name, address, slice, length: library.packed, hash: None }
}

fn measured(files: &dyn Files, place: &Path) -> Result<Option<u64>, Failure> {
    match files.length(place) {
        Ok(length) => Ok(Some(length)),
        Err(Failure::Missing(_)) => Ok(None),
        Err(failure) => Err(failure),
    }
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
        let mut unpacked = 0_u64;
        let mut packed = 0_u64;
        for needed in self.needed {
            let place = stage.join(needed.library.name);
            if measured(files, &place)? == Some(needed.library.length) {
                continue;
            }
            let owed = owed(files, &packed_beside(&place), needed.library.packed)?;
            unpacked = unpacked.saturating_add(needed.library.length);
            packed = packed.saturating_add(owed.arriving).saturating_add(owed.joining);
        }
        Ok(unpacked.saturating_add(packed))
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
        let packed = packed_beside(place);
        if sound(staging.files, place, &self.library, &|| staging.deadline())? {
            tally.hold(self.library.packed);
            return Ok(clear(staging.files, &packed)?);
        }
        clear(staging.files, place)?;
        staging.stage(&packed, &wanted(self), tally)?;
        unpack(staging, &packed, place, &self.library)
    }
}
