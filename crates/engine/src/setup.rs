use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use sift_convert::{Chooser, Converter, Converters, DRAWING_VERSION, PageDrawer, Process};
use sift_core::time::Moment;
use sift_encode::Encoder;
use sift_search::answer::{Learned, Offer, Scope};
use sift_sync::Drawers;
use sift_sync::folder::Folder;

use crate::access::Granted;
use crate::config::{Config, NO_COLLECTION, Origin, unknown};
use crate::far::Distant;
use crate::fault::Fault;
use crate::home::{Home, Standing, stored_source};
use crate::lending::{Lending, LentFrom, LentModel, REMOVED, UNSET};
use crate::local::{Local, open};
use crate::models::{ModelsHeld, ModelsMade, Outfit};
use crate::reply::Described;
use crate::tuning::Tuning;

const DRAWING_PROCESSES: usize = 1;
const UNQUOTED: &str = "-_./\\:~";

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
    leaving: BTreeMap<String, Weak<Local>>,
    pub(crate) models: ModelsHeld,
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
    Drawers { open: Arc::new(open), count: DRAWING_PROCESSES, version: DRAWING_VERSION }
}

fn offered<M: ?Sized>(held: &Result<Arc<M>, Fault>, reach: &Granted) -> Offer<M> {
    match held {
        Ok(model) => Offer::Ready(Arc::clone(model)),
        Err(why) => Offer::Unready(crate::veil::said(reach, why)),
    }
}

impl Setup {
    pub(crate) fn build(home: &Home, outfit: &Outfit<'_>, opened: Standing, before: Option<&Self>) -> Self {
        let Standing { config, fault } = opened;
        let Outfit { converter, helpers, .. } = *outfit;
        let mut local = BTreeMap::new();
        let folders = config.collections.iter().filter_map(|(name, origin)| Some((name, origin.folder()?)));
        for (name, folder) in folders {
            let held = before.and_then(|before| kept(before, name));
            let judged = before.is_some_and(|before| serves(before, name, folder));
            let allowed = if judged { Ok(()) } else { apart(home, folder) };
            let taken = || held.map_or_else(|| open(home, &home.store(name), helpers), Ok);
            local.insert(name.clone(), allowed.and_then(|()| taken()));
        }
        let leaving = before.map_or_default(|before| leaving(before, &local));
        let models = ModelsHeld::build(&ModelsMade { home, outfit, config: &config }, before.map(|kept| &kept.models));
        let converters = paced(home, converter, &config.tuning, before);
        let drawers = drawing(home, converter, &config.tuning);
        Self { config, fault, local, leaving, models, converters, drawers, tried: home.clock.now() }
    }

    pub(crate) fn converter(&self) -> Arc<dyn Converter> {
        let unread: BTreeSet<String> = self.config.tuning.unread_kinds().into_iter().map(str::to_owned).collect();
        let held = Arc::clone(&self.converters);
        Arc::new(Chooser::new(held, unread))
    }

    pub(crate) fn lending(&self, name: &str) -> Lending<dyn Encoder> {
        if !self.config.collections.contains_key(name) {
            return Lending::Gone(REMOVED.to_owned());
        }
        match &self.models.encoders {
            None => Lending::Gone(UNSET.to_owned()),
            Some(Ok(encoder)) => Lending::Model(LentModel {
                model: Arc::clone(encoder),
                from: LentFrom::of(&self.config, &self.config.model),
            }),
            Some(Err(why)) => Lending::Gone(why.to_string()),
        }
    }

    pub(crate) fn sound(&self) -> Result<(), Fault> {
        self.fault.as_ref().map_or(Ok(()), |fault| Err(Fault::Failed(fault.clone())))
    }

    pub(crate) fn held(&self, home: &Home) -> Result<Vec<Described>, Fault> {
        let stores = home.stores()?.into_iter().filter(|name| !self.config.collections.contains_key(name));
        let written = |name: &str| self.leaving.get(name).is_some_and(|held| held.strong_count() > 0);
        let erasable = |name: &str| {
            if self.fault.is_some() || written(name) {
                return String::new();
            }
            format!(", or delete the folder {}", home.store(name).display())
        };
        let held = |name: String| held_store(home, &name, &erasable).unwrap_or_else(|fault| stray(home, name, &fault));
        Ok(stores.map(held).collect())
    }

    pub(crate) fn learned(&self, scopes: &[Scope], reach: &Granted) -> Learned {
        let encoded = |scope: &Scope| scope.collection.snapshot().parts().iter().any(|part| !part.vectors.is_empty());
        let meaning = match &self.models.encoders {
            None => Offer::Off,
            Some(held) if scopes.iter().any(encoded) => offered(held, reach),
            Some(_) => Offer::Unencoded,
        };
        self.models.seek();
        Learned { meaning, ranking: self.models.rankers.as_ref().map_or(Offer::Off, |held| offered(held, reach)) }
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

fn serves(before: &Setup, name: &str, folder: &Path) -> bool {
    matches!(before.local.get(name), Some(Ok(_))) && before.folder(name) == folder
}

fn kept(before: &Setup, name: &str) -> Option<Arc<Local>> {
    if let Some(Ok(held)) = before.local.get(name) {
        return Some(Arc::clone(held));
    }
    before.leaving.get(name)?.upgrade()
}

fn leaving(before: &Setup, now: &BTreeMap<String, Result<Arc<Local>, Fault>>) -> BTreeMap<String, Weak<Local>> {
    let names = before.local.keys().chain(before.leaving.keys());
    let gone = names.filter(|name| !matches!(now.get(*name), Some(Ok(_))));
    gone.filter_map(|name| Some((name.clone(), Arc::downgrade(&kept(before, name)?)))).collect()
}

fn apart(home: &Home, folder: &Path) -> Result<(), Fault> {
    if Folder::overlaps(folder, &home.folder) { Ok(Folder::apart(folder, &home.folder)?) } else { Ok(()) }
}

fn stray(home: &Home, name: String, fault: &Fault) -> Described {
    let folder = home.store(&name);
    let why =
        format!("named by no collection, and no store that can be read: {fault}; it lies at {}", folder.display());
    Described { name, fault: Some(why), ..Described::default() }
}

fn held_store(home: &Home, name: &str, erasable: &dyn Fn(&str) -> String) -> Result<Described, Fault> {
    let source = stored_source(home, name)?.unwrap_or_default();
    let from = match source.as_str() {
        "" => "FOLDER".to_owned(),
        plain if plain.chars().all(|letter| letter.is_alphanumeric() || UNQUOTED.contains(letter)) => plain.to_owned(),
        odd => format!("\"{odd}\""),
    };
    let again = format!("add it again under its name and source with `sift add {name} {from}`");
    let fault = format!("held, named by no collection: {again}{}", erasable(name));
    Ok(Described { name: name.to_owned(), source, fault: Some(fault), ..Described::default() })
}
