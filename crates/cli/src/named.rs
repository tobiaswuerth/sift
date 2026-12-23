use std::path::{Path, PathBuf, absolute};

use sift_core::time::Deadline;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, PACKAGES};
use sift_engine::model::MODEL_LOADING;
use sift_fetch::fetch::present;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, Dial, STALL_PATIENCE, Wish, brought};
use sift_fetch::progress::Onlooker;
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::offered::{Provided, lookup, plain};
use sift_model::package::Trust;
use sift_model::unfit::Unfit;
use sift_sync::folder::Folder;

const NO_FOLDER: &str = "and no folder of that name is here";

pub struct Offering<'a> {
    pub entries: &'a [Provided],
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

pub fn fetched(home: &Home, entry: &Provided, offering: &mut Offering<'_>) -> Result<PathBuf, Unfetched> {
    let packages = home.folder.join(PACKAGES);
    let bringing = Bringing {
        files: home.files.as_ref(),
        clock: home.clock.as_ref(),
        packages: &packages,
        dial: offering.dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
    };
    let wish = Wish { entries: offering.entries, name: entry.name, kind: Some(entry.kind) };
    brought(&bringing, &wish, offering.onlooker)
}
