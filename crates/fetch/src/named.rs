use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::Purpose;
use sift_model::offered::{Provided, lookup};
use sift_model::package::Trust;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::fetch::{Fetching, Places, STAGING, obtained, present};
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
    pub packages: &'a Path,
    pub dial: Dial<'a>,
    pub patience: Duration,
    pub checking: Duration,
}

fn listed<'a>(wish: &Wish<'a>) -> Result<&'a Provided, Unfit> {
    let found = lookup(wish.entries, wish.name, wish.kind.unwrap_or(Purpose::Embedding));
    let other = wish.kind.is_none() && matches!(&found, Err(Unfit::WrongKind { .. }));
    if other { lookup(wish.entries, wish.name, Purpose::Ranking) } else { found }
}

pub fn brought(bringing: &Bringing<'_>, wish: &Wish<'_>, onlooker: &mut dyn Onlooker) -> Result<PathBuf, Unfetched> {
    let entry = listed(wish)?;
    let place = bringing.packages.join(entry.hash);
    if present(bringing.files, &place, Trust::Contents, Deadline::within(bringing.clock, bringing.checking))? {
        return Ok(place);
    }
    let transport = (bringing.dial)()?;
    let staging = bringing.packages.join(STAGING);
    let fetching = Fetching {
        files: bringing.files,
        transport: transport.as_ref(),
        clock: bringing.clock,
        places: Places { packages: bringing.packages, staging: &staging },
        patience: bringing.patience,
        checking: bringing.checking,
    };
    obtained(&fetching, entry, onlooker)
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
