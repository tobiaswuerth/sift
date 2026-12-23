use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::Purpose;
use sift_model::libraries::{ModelRoute, Needed};
use sift_model::offered::{Provided, lookup};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::fetch::{Fetching, Load, Obtained, Places, STAGING, obtained};
use crate::libraries::RouteLibraries;
use crate::progress::Onlooker;
use crate::transport::Transport;
use crate::unfetched::Unfetched;

pub const STALL_PATIENCE: Duration = Duration::from_secs(30);
pub const CHECK_PATIENCE: Duration = Duration::from_mins(10);

pub type Dial<'a> = &'a dyn Fn() -> Result<Box<dyn Transport>, Unfetched>;

#[derive(Clone, Copy)]
pub struct Wish<'a> {
    pub entries: &'a [Provided],
    pub name: &'a str,
    pub kind: Option<Purpose>,
}

#[derive(Clone, Copy)]
pub struct Bringing<'a> {
    pub files: &'a dyn Files,
    pub clock: &'a dyn Clock,
    pub shelf: &'a Path,
    pub dial: Dial<'a>,
    pub patience: Duration,
    pub checking: Duration,
}

fn listed<'a>(wish: &Wish<'a>) -> Result<&'a Provided, Unfit> {
    let found = lookup(wish.entries, wish.name, wish.kind.unwrap_or(Purpose::Embedding));
    let other = wish.kind.is_none() && matches!(&found, Err(Unfit::WrongKind { .. }));
    if other { lookup(wish.entries, wish.name, Purpose::Ranking) } else { found }
}

fn bring(bringing: &Bringing<'_>, load: &dyn Load, onlooker: &mut dyn Onlooker) -> Result<Obtained, Unfetched> {
    let transport = (bringing.dial)()?;
    let staging = bringing.shelf.join(STAGING);
    let fetching = Fetching {
        files: bringing.files,
        transport: transport.as_ref(),
        clock: bringing.clock,
        places: Places { shelf: bringing.shelf, staging: &staging },
        patience: bringing.patience,
        checking: bringing.checking,
    };
    obtained(&fetching, load, onlooker)
}

pub fn shelved(bringing: &Bringing<'_>, load: &dyn Load, onlooker: &mut dyn Onlooker) -> Result<PathBuf, Unfetched> {
    let place = bringing.shelf.join(load.folder());
    let whole = load.whole(bringing.files, &place, Deadline::within(bringing.clock, bringing.checking))?;
    if whole { Ok(place) } else { Ok(bring(bringing, load, onlooker)?.place) }
}

pub fn brought(bringing: &Bringing<'_>, wish: &Wish<'_>, onlooker: &mut dyn Onlooker) -> Result<PathBuf, Unfetched> {
    shelved(bringing, listed(wish)?, onlooker)
}

pub fn licence(
    bringing: &Bringing<'_>,
    route: ModelRoute,
    text: Needed,
    onlooker: &mut dyn Onlooker,
) -> Result<String, Unfetched> {
    let alone = [text];
    let held = bring(bringing, &RouteLibraries::new(route, &alone), onlooker)?;
    let deadline = Deadline::within(bringing.clock, bringing.checking);
    let bytes = bringing.files.read(&held.place.join(text.library.name), 0, text.library.length, deadline)?;
    bringing.files.erase(&held.place)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn announce(
    bringing: &Bringing<'_>,
    wish: &Wish<'_>,
    onlooker: &mut dyn Onlooker,
    out: &mut dyn Write,
) -> Result<(), Unfetched> {
    let placed = brought(bringing, wish, onlooker)?;
    let unsaid = |error: std::io::Error| Failure::Refused { path: placed.clone(), reason: error.to_string() };
    Ok(writeln!(out, "{}", placed.display()).map_err(unsaid)?)
}
