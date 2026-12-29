use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sift_agent::greeting::{FilesNews, FilesTold, PackageLocator, Vicinity};
use sift_agent::machine::FilesArrived;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_engine::home::Home;
use sift_engine::starter::Starter;
use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, STALL_PATIENCE, Wish, brought};
use sift_fetch::progress::{Arrived, Onlooker};
use sift_fetch::transport::Transport;
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::RECIPE_FILE;
use sift_model::offered::Provided;
use sift_proto::asks::PackageAt;
use sift_sched::pool::unbroken;

pub const MOST_FETCHES: usize = 16;
const FETCH_UNSTARTED: &str = "no thread could be started to fetch them";

pub enum ShelfNews<'a> {
    Begun { name: &'a str, shelf: &'a Path },
    Brought { name: &'a str },
    Unfetched { name: &'a str, why: &'a str },
}

impl fmt::Display for ShelfNews<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Begun { name, shelf } => write!(formatter, "fetching the files of {name} into {}", shelf.display()),
            Self::Brought { name } => write!(formatter, "the files of {name} are here"),
            Self::Unfetched { name, why } => write!(formatter, "the files of {name} could not be fetched: {why}"),
        }
    }
}

pub type ShelfDial = Arc<dyn Fn() -> Result<Box<dyn Transport>, Unfetched> + Send + Sync>;
pub type ShelfTold = Arc<dyn Fn(&ShelfNews<'_>) + Send + Sync>;

pub struct ShelfMade {
    pub home: Home,
    pub folder: PathBuf,
    pub entries: &'static [Provided],
    pub dial: ShelfDial,
    pub spawn: Starter,
    pub told: ShelfTold,
}

#[derive(Default)]
struct FetchesRunning {
    packages: BTreeSet<ContentHash>,
}

impl FetchesRunning {
    fn full(&self) -> bool {
        self.packages.len() >= MOST_FETCHES
    }
}

struct ShelfWatch {
    package: ContentHash,
    files: FilesTold,
    share: Option<u64>,
}

impl Onlooker for ShelfWatch {
    fn tell(&mut self, step: &Arrived<'_>) {
        let arrived = FilesArrived { held: step.held, length: step.length };
        let share = Some(arrived.share());
        if share != self.share {
            self.share = share;
            (self.files)(FilesNews::Arriving { package: self.package, arrived });
        }
    }
}

struct AgentShelf {
    made: ShelfMade,
    fetching: Mutex<FetchesRunning>,
}

impl AgentShelf {
    fn fetch(&self, entry: &Provided, watch: &mut ShelfWatch) -> Option<String> {
        let ShelfMade { home, folder, entries, dial, .. } = &self.made;
        let bringing = Bringing {
            files: home.files.as_ref(),
            clock: home.clock.as_ref(),
            dial: dial.as_ref(),
            patience: STALL_PATIENCE,
            checking: CHECK_PATIENCE,
            at_once: FILES_AT_ONCE,
        };
        let wish = Wish { entries, name: entry.name, kind: Some(entry.kind), shelf: folder };
        brought(&bringing, &wish, watch).err().map(|unfetched| unfetched.to_string())
    }

    fn fetched(&self, entry: &Provided, mut watch: ShelfWatch) -> Option<String> {
        let (told, name) = (self.made.told.as_ref(), entry.name);
        told(&ShelfNews::Begun { name, shelf: &self.made.folder });
        let failed = unbroken(|| self.fetch(entry, &mut watch)).unwrap_or_else(|lost| Some(lost.to_string()));
        told(&failed.as_deref().map_or(ShelfNews::Brought { name }, |why| ShelfNews::Unfetched { name, why }));
        failed
    }

    fn bring(self: &Arc<Self>, entry: &'static Provided, coming: &PackageAt, files: &FilesTold) -> bool {
        let package = coming.hash;
        let mut fetching = locked(&self.fetching);
        if fetching.packages.contains(&package) {
            return true;
        }
        if fetching.full() {
            return false;
        }
        let (held, ended) = (Arc::clone(self), Arc::clone(files));
        let bringing = move || {
            let watch = ShelfWatch { package, files: Arc::clone(&ended), share: None };
            let failed = held.fetched(entry, watch);
            let mut running = locked(&held.fetching);
            running.packages.remove(&package);
            ended(FilesNews::Brought { package, failed });
        };
        files(FilesNews::Coming { package, folder: coming.folder.clone() });
        fetching.packages.insert(package);
        if let Err(error) = (self.made.spawn)("sift-agent-fetch".to_owned(), Box::new(bringing)) {
            fetching.packages.remove(&package);
            files(FilesNews::Brought { package, failed: Some(format!("{FETCH_UNSTARTED}: {error}")) });
        }
        true
    }

    fn placed(self: &Arc<Self>, caller: Vicinity, mut told: PackageAt, files: &FilesTold) -> Option<PackageAt> {
        let ShelfMade { home, folder, entries, .. } = &self.made;
        let named = told.hash.to_string();
        let here = folder.join(&named);
        let provided = entries.iter().find(|entry| entry.hash == named);
        let lies = |name: &str| home.files.length(&here.join(name));
        let whole = provided.map_or_else(
            || lies(RECIPE_FILE).is_ok(),
            |entry| entry.files.iter().all(|pin| lies(pin.name).is_ok_and(|length| length == pin.length)),
        );
        if !whole && caller == Vicinity::Near {
            return Some(told);
        }
        told.folder = here.to_string_lossy().into_owned();
        if whole {
            return Some(told);
        }
        provided.filter(|entry| self.bring(entry, &told, files)).map(|_| told)
    }
}

#[must_use]
pub fn package_places(made: ShelfMade) -> PackageLocator {
    let shelf = Arc::new(AgentShelf { made, fetching: Mutex::default() });
    Arc::new(move |caller, told, files| shelf.placed(caller, told, &files))
}
