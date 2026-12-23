use std::path::{Path, PathBuf, absolute};

use sift_core::time::Deadline;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, PACKAGES, RUNTIMES};
use sift_engine::model::MODEL_LOADING;
use sift_fetch::fetch::present;
use sift_fetch::libraries::{RouteLibraries, sweep};
use sift_fetch::named::{Bringing, CHECK_PATIENCE, Dial, STALL_PATIENCE, licence, shelved};
use sift_fetch::progress::Onlooker;
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::libraries::{Libraries, ModelRoute, Needed, folder};
use sift_model::offered::{Provided, lookup, plain};
use sift_model::package::Trust;
use sift_model::supplied::HERE;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;

const NO_FOLDER: &str = "and no folder of that name is here";

pub struct Offering<'a> {
    pub entries: &'a [Provided],
    pub libraries: &'a [Libraries],
    pub dial: Dial<'a>,
    pub onlooker: &'a mut dyn Onlooker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parcel<'a> {
    pub entry: &'a Provided,
    pub place: PathBuf,
    pub here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whereabouts<'a> {
    Folder(PathBuf),
    Offered(Parcel<'a>),
}

#[derive(Clone, Copy)]
pub struct Packages<'a> {
    pub home: &'a Home,
    pub entries: &'a [Provided],
    pub trust: Trust,
}

fn unlisted(unfit: &Unfit) -> Fault {
    let unknown = matches!(unfit, Unfit::Unlisted { .. });
    if unknown { Fault::Refused(format!("{unfit}, {NO_FOLDER}")) } else { Fault::failed(unfit) }
}

pub(crate) fn place(home: &Home, entry: &Provided) -> PathBuf {
    home.folder.join(PACKAGES).join(entry.hash)
}

impl<'a> Packages<'a> {
    pub fn whereabouts(&self, written: &Path, kind: Purpose) -> Result<Whereabouts<'a>, Fault> {
        let named = written.to_str().filter(|text| plain(text) && !written.is_dir());
        let Some(name) = named else { return Ok(Whereabouts::Folder(absolute(written).map_err(Fault::refused)?)) };
        self.offered(lookup(self.entries, name, kind).map_err(|unfit| unlisted(&unfit))?)
    }

    pub(crate) fn held(&self, folder: &Path) -> Result<Whereabouts<'a>, Fault> {
        let entry = self.entries.iter().find(|entry| Folder::same(&place(self.home, entry), folder));
        entry.map_or_else(|| Ok(Whereabouts::Folder(folder.to_owned())), |entry| self.offered(entry))
    }

    fn offered(&self, entry: &'a Provided) -> Result<Whereabouts<'a>, Fault> {
        let place = place(self.home, entry);
        let patience = if self.trust == Trust::Contents { CHECK_PATIENCE } else { MODEL_LOADING };
        let deadline = Deadline::within(self.home.clock.as_ref(), patience);
        let here = present(self.home.files.as_ref(), &place, self.trust, deadline).map_err(Fault::failed)?;
        Ok(Whereabouts::Offered(Parcel { entry, place, here }))
    }
}

fn through<T>(
    home: &Home,
    shelf: &str,
    offering: &mut Offering<'_>,
    act: impl FnOnce(&Bringing<'_>, &mut dyn Onlooker) -> T,
) -> T {
    let shelf = home.folder.join(shelf);
    let bringing = Bringing {
        files: home.files.as_ref(),
        clock: home.clock.as_ref(),
        shelf: &shelf,
        dial: offering.dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
    };
    act(&bringing, offering.onlooker)
}

pub fn fetched(home: &Home, entry: &Provided, offering: &mut Offering<'_>) -> Result<PathBuf, Unfetched> {
    through(home, PACKAGES, offering, |bringing, onlooker| shelved(bringing, entry, onlooker))
}

pub(crate) fn supplied(
    home: &Home,
    route: ModelRoute,
    needed: &[Needed],
    offering: &mut Offering<'_>,
) -> Result<PathBuf, Unfetched> {
    let libraries = RouteLibraries::new(route, needed);
    through(home, RUNTIMES, offering, |bringing, onlooker| shelved(bringing, &libraries, onlooker))
}

pub(crate) fn licence_text(
    home: &Home,
    route: ModelRoute,
    text: Needed,
    offering: &mut Offering<'_>,
) -> Result<String, Unfetched> {
    through(home, RUNTIMES, offering, |bringing, onlooker| licence(bringing, route, text, onlooker))
}

pub(crate) fn tidy(home: &Home, route: ModelRoute, brought: &Path, tables: &[Libraries]) -> Result<(), Unfetched> {
    let _held = match Lock::hold(&home.folder) {
        Ok(held) => held,
        Err(Failure::Owned(_)) => return Ok(()),
        Err(failure) => return Err(failure.into()),
    };
    let others = tables.iter().filter(|libraries| libraries.system == HERE && libraries.route != route);
    let folders = others.flat_map(|libraries| libraries.kinds().into_iter().map(|kind| folder(libraries.route, &kind)));
    let made = brought.file_name().map(|name| name.to_string_lossy().into_owned());
    let kept: Vec<String> = folders.chain(made).collect();
    sweep(home.files.as_ref(), &home.folder.join(RUNTIMES), &kept)
}
