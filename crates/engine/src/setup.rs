use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_convert::{Chooser, Converter, Converters, PageDrawer, Process};
use sift_core::help::Helpers;
use sift_core::time::Moment;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_search::answer::{Learned, Offer, Scope};
use sift_store::lock::Lock;
use sift_sync::Drawers;

use crate::access::Granted;
use crate::config::{Config, NO_COLLECTION, Origin, unknown};
use crate::far::Distant;
use crate::fault::Fault;
use crate::home::{Home, Standing, stored_source};
use crate::jobs::{REMOVED, UNSET};
use crate::lending::Lending;
use crate::reply::Described;
use crate::slots::{Earlier, ModelSlots, Outfit};
use crate::tuning::Tuning;

const DRAWING_PROCESSES: usize = 1;
const UNENCODED: &str = "no passage is encoded yet: sync to encode them";

pub(crate) struct Local {
    pub(crate) collection: Arc<Collection>,
    _lock: Lock,
}

pub(crate) struct Broken {
    pub(crate) name: String,
    pub(crate) fault: Fault,
}

#[derive(Default)]
pub(crate) struct Scoped {
    pub(crate) scopes: Vec<Scope>,
    pub(crate) held: Vec<Arc<Local>>,
    pub(crate) distant: Vec<Distant>,
    pub(crate) broken: Vec<Broken>,
}

impl Scoped {
    pub(crate) fn filled(self) -> Result<Self, Fault> {
        if self.scopes.is_empty() && self.distant.is_empty() && self.broken.is_empty() {
            return Err(Fault::Misasked(NO_COLLECTION.to_owned()));
        }
        Ok(self)
    }
}

pub(crate) struct Setup {
    pub(crate) config: Config,
    pub(crate) fault: Option<String>,
    pub(crate) local: BTreeMap<String, Result<Arc<Local>, Fault>>,
    pub(crate) models: ModelSlots,
    pub(crate) converters: Arc<Converters>,
    pub(crate) drawers: Drawers,
    pub(crate) tried: Moment,
}

fn paced(home: &Home, program: &Path, tuning: &Tuning, before: Option<&Setup>) -> Arc<Converters> {
    let kept = before.filter(|earlier| {
        let held = &earlier.config.tuning;
        held.file_patience == tuning.file_patience && held.convert_memory == tuning.convert_memory
    });
    kept.map_or_else(
        || Converters::spawned(program, Arc::clone(&home.clock), tuning.file_patience, tuning.convert_memory),
        |earlier| Arc::clone(&earlier.converters),
    )
}

fn drawing(home: &Home, program: &Path, tuning: &Tuning) -> Drawers {
    let (path, clock) = (program.to_path_buf(), Arc::clone(&home.clock));
    let (patience, memory) = (tuning.file_patience, tuning.convert_memory);
    let open = move || {
        let drawer: Box<dyn PageDrawer> = Box::new(Process::start(&path, patience, Some(memory), Arc::clone(&clock))?);
        Ok(drawer)
    };
    Drawers { open: Arc::new(open), count: DRAWING_PROCESSES }
}

impl Setup {
    pub(crate) fn build(home: &Home, outfit: &Outfit<'_>, opened: Standing, before: Option<&Self>) -> Self {
        let Standing { config, fault } = opened;
        let Outfit { converter, helpers, .. } = *outfit;
        let mut local = BTreeMap::new();
        for (name, _) in config.collections.iter().filter(|(_, origin)| origin.folder().is_some()) {
            let kept = before.and_then(|before| before.local.get(name)).filter(|held| held.is_ok());
            let held = kept.map_or_else(|| open(home, &home.store(name), helpers).map(Arc::new), Clone::clone);
            local.insert(name.clone(), held);
        }
        let earlier = before.map(|before| Earlier { config: &before.config, models: &before.models });
        let models = ModelSlots::build(home, outfit, &config, earlier);
        let converters = paced(home, converter, &config.tuning, before);
        let drawers = drawing(home, converter, &config.tuning);
        Self { config, fault, local, models, converters, drawers, tried: home.clock.now() }
    }

    pub(crate) fn converter(&self) -> Arc<dyn Converter> {
        let unread: BTreeSet<String> = self.config.tuning.unread_kinds().into_iter().map(str::to_owned).collect();
        let held = Arc::clone(&self.converters);
        Arc::new(Chooser::new(held, unread))
    }

    pub(crate) fn lending(&self, name: &str) -> Lending<dyn Encoder> {
        if !self.config.collections.contains_key(name) {
            return Lending::Gone(REMOVED);
        }
        self.models.encoders.clone().map_or(Lending::Gone(UNSET), Lending::Slot)
    }

    pub(crate) fn sound(&self) -> Result<(), Fault> {
        self.fault.as_ref().map_or(Ok(()), |fault| Err(Fault::Failed(fault.clone())))
    }

    pub(crate) fn held(&self, home: &Home) -> Result<Vec<Described>, Fault> {
        let mut held = Vec::new();
        for name in home.stores()? {
            if !self.config.collections.contains_key(&name) {
                held.push(held_store(home, &name)?);
            }
        }
        Ok(held)
    }

    pub(crate) fn learned(&self, scopes: &[Scope], reach: &Granted) -> Learned {
        let encoded = |scope: &Scope| scope.collection.snapshot().parts().iter().any(|part| !part.vectors.is_empty());
        let meaning = match &self.models.encoders {
            None => Offer::Off,
            Some(slot) if scopes.iter().any(encoded) => slot.offer(reach),
            Some(_) => Offer::Unready(UNENCODED.to_owned()),
        };
        Learned { meaning, ranking: self.models.rankers.as_ref().map_or(Offer::Off, |slot| slot.offer(reach)) }
    }

    pub(crate) fn scoped(&self, names: &[String], reach: &Granted) -> Result<Scoped, Fault> {
        let known: Vec<&str> =
            self.config.collections.keys().filter(|name| reach.admits(name)).map(String::as_str).collect();
        if let Some(name) = names.iter().find(|name| !known.contains(&name.as_str())) {
            return Err(unknown(name, &known));
        }
        let mut scoped = Scoped::default();
        let chosen = |name: &&String| (names.is_empty() || names.contains(name)) && reach.admits(name);
        for (name, local) in self.local.iter().filter(|(name, _)| chosen(name)) {
            match local {
                Ok(local) => {
                    scoped.scopes.push(Scope { name: name.clone(), collection: Arc::clone(&local.collection) });
                    scoped.held.push(Arc::clone(local));
                }
                Err(fault) => scoped.broken.push(Broken { name: name.clone(), fault: fault.clone() }),
            }
        }
        for (name, origin) in self.config.collections.iter().filter(|(name, _)| chosen(name)) {
            if let Origin::Remote(remote) = origin {
                scoped.distant.push(Distant { name: name.clone(), remote: remote.clone() });
            }
        }
        Ok(scoped)
    }

    pub(crate) fn folder(&self, name: &str) -> PathBuf {
        self.config.collections.get(name).and_then(Origin::folder).map_or_default(Path::to_path_buf)
    }

    pub(crate) fn source(&self, name: &str) -> String {
        self.folder(name).to_string_lossy().into_owned()
    }

    pub(crate) fn faulty(&self, broken: &Broken) -> Described {
        Described {
            name: broken.name.clone(),
            source: self.source(&broken.name),
            fault: Some(broken.fault.to_string()),
            ..Described::default()
        }
    }
}

fn open(home: &Home, store: &Path, helpers: &Arc<dyn Helpers>) -> Result<Local, Fault> {
    let lock = Lock::hold(store)?;
    let collection = Collection::open(Arc::clone(&home.files), Arc::clone(&home.clock), store, Arc::clone(helpers))?;
    Ok(Local { collection: Arc::new(collection), _lock: lock })
}

fn held_store(home: &Home, name: &str) -> Result<Described, Fault> {
    let source = stored_source(home, name)?.unwrap_or_default();
    let again = if source.is_empty() {
        format!("add it again under its name and source with `sift add {name} FOLDER`")
    } else {
        format!("add it again under its name and source with `sift add {name} {source}`")
    };
    let folder = home.store(name);
    let fault = format!("held, named by no collection: {again}, or delete the folder {}", folder.display());
    Ok(Described { name: name.to_owned(), source, fault: Some(fault), ..Described::default() })
}
