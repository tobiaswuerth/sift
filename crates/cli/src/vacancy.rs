use std::collections::BTreeMap;

use sift_engine::config::{Config, Origin};
use sift_engine::door::vacated;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, stored_source};
use sift_store::failure::Failure;
use sift_store::lock::Lock;

pub(crate) struct Vacancy<'a> {
    home: &'a Home,
    held: Option<Lock>,
}

fn left_over(home: &Home, name: &str, origin: &Origin) -> Result<bool, Fault> {
    if home.stores()?.iter().all(|store| store != name) {
        return Ok(false);
    }
    let Origin::Folder(folder) = origin else { return Ok(true) };
    let source = folder.to_string_lossy().into_owned();
    Ok(stored_source(home, name)? != Some(source))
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
    pub(crate) fn sought(home: &'a Home, wanted: &BTreeMap<String, Origin>) -> Result<Self, Fault> {
        let config = home.read()?;
        for (name, origin) in wanted.iter().filter(|(name, _)| !config.collections.contains_key(*name)) {
            if left_over(home, name, origin)? {
                return Ok(Self { home, held: Some(owned(name, vacated(home))?) });
            }
        }
        Ok(Self { home, held: None })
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
