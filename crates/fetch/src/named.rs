use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::Purpose;
use sift_model::offered::{Provided, lookup};
use sift_store::files::Files;

use crate::abreast::{LoadOrder, abreast};
use crate::fetch::{Fetching, Load, Places, STAGING};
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
    pub kind: Purpose,
    pub shelf: &'a Path,
}

#[derive(Clone, Copy)]
pub struct ShelvedLoad<'a> {
    pub shelf: &'a Path,
    pub load: &'a dyn Load,
}

#[derive(Clone, Copy)]
pub struct Bringing<'a> {
    pub files: &'a dyn Files,
    pub clock: &'a dyn Clock,
    pub dial: Dial<'a>,
    pub patience: Duration,
    pub checking: Duration,
    pub at_once: usize,
}

impl<'a> Bringing<'a> {
    fn order(&self, transport: &'a dyn Transport, shelving: &ShelvedLoad<'a>, staging: &'a Path) -> LoadOrder<'a> {
        let Self { files, clock, patience, checking, .. } = *self;
        let places = Places { shelf: shelving.shelf, staging };
        LoadOrder { fetching: Fetching { files, transport, clock, places, patience, checking }, load: shelving.load }
    }
}

pub fn shelved(
    bringing: &Bringing<'_>,
    shelvings: &[ShelvedLoad<'_>],
    onlooker: &mut dyn Onlooker,
) -> Vec<Result<PathBuf, Unfetched>> {
    let transport = match (bringing.dial)() {
        Ok(transport) => transport,
        Err(unfetched) => return vec![Err(unfetched); shelvings.len()],
    };
    let stagings: Vec<PathBuf> = shelvings.iter().map(|shelving| shelving.shelf.join(STAGING)).collect();
    let shelving = shelvings.iter().zip(&stagings);
    let orders: Vec<LoadOrder<'_>> =
        shelving.map(|(shelving, staging)| bringing.order(transport.as_ref(), shelving, staging)).collect();
    abreast(&orders, bringing.at_once, onlooker)
}

pub fn brought(bringing: &Bringing<'_>, wish: &Wish<'_>, onlooker: &mut dyn Onlooker) -> Result<PathBuf, Unfetched> {
    let load = lookup(wish.entries, wish.name, wish.kind)?;
    let place = wish.shelf.join(load.folder());
    if load.whole(bringing.files, &place, Deadline::within(bringing.clock, bringing.checking))? {
        return Ok(place);
    }
    shelved(bringing, &[ShelvedLoad { shelf: wish.shelf, load }], onlooker)
        .into_iter()
        .try_for_each(|placed| placed.map(drop))?;
    Ok(place)
}
