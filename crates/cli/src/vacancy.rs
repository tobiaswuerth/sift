use std::path::Path;

use sift_engine::config::{Config, Origin};
use sift_engine::door::vacated;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, stored_source};
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;

pub(crate) struct Vacancy<'a> {
    home: &'a Home,
    held: Option<Lock>,
}

fn left_over(home: &Home, name: &str, origin: &Origin) -> Result<bool, Fault> {
    if home.stores()?.iter().all(|store| store != name) {
        return Ok(false);
    }
    let Origin::Folder(folder) = origin else { return Ok(true) };
    Ok(stored_source(home, name)?.is_none_or(|source| !Folder::same(Path::new(&source), folder)))
}

fn owned(name: &str, held: Result<Lock, Failure>) -> Result<Lock, Fault> {
    match held {
        Err(Failure::Owned(_)) => Err(Fault::Refused(format!(
            "the store of a collection `{name}` removed earlier is still held by the running engine: run `sift stop` \
             first, or pick another name"
        ))),
        held => Ok(held?),
    }
}

impl<'a> Vacancy<'a> {
    pub(crate) fn sought(home: &'a Home, name: &str, origin: &Origin) -> Result<Self, Fault> {
        let held = if left_over(home, name, origin)? { Some(owned(name, vacated(home))?) } else { None };
        Ok(Self { home, held })
    }

    pub(crate) fn enter(&self, config: &mut Config, name: &str, origin: Origin) -> Result<(), Fault> {
        if left_over(self.home, name, &origin)? {
            let _held = match self.held {
                Some(_) => None,
                None => Some(owned(name, Lock::hold(&self.home.folder))?),
            };
            self.home.erase(name)?;
        }
        config.dimensions.remove(name);
        config.collections.insert(name.to_owned(), origin);
        Ok(())
    }
}
