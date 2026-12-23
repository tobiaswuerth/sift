use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::Hashing;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_model::offered::SCHEME;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::inflow::{BodyEnd, Inflow, least_in};
use crate::progress::{Arrived, Onlooker, Rate};
use crate::transport::{Arrival, Download, Served, Slice, Transport};
use crate::unfetched::{Marred, Unfetched};

const PART: &str = ".part";
const JOINED: &str = ".joined";
const READ_PIECE: u64 = 8 << 20;
pub(crate) const MOST_MOVES: usize = 5;
const PARTIAL: u16 = 206;
const UNSATISFIABLE: u16 = 416;
pub const MOST_PARTS: usize = 1 << 8;
const ENDED_EARLY: &str = "the server ended its answer early";

pub struct Staging<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) transport: &'a dyn Transport,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) patience: Duration,
}

pub struct Telling<'a> {
    pub(crate) pace: Rate,
    pub(crate) progress: &'a mut dyn Onlooker,
}

#[derive(Default)]
struct Staged {
    parts: Vec<PathBuf>,
    length: u64,
    hashing: Hashing,
}

fn suffixed(place: &Path, suffix: &str) -> PathBuf {
    let mut name = place.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn part(place: &Path, number: usize) -> PathBuf {
    suffixed(place, &format!("{PART}{number}"))
}

fn parts(files: &dyn Files, place: &Path) -> Result<Vec<PathBuf>, Failure> {
    let listed = files.list(place.parent().unwrap_or(place))?;
    let leaf = place.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
    if listed.contains(&format!("{leaf}{JOINED}")) {
        return Ok(vec![suffixed(place, JOINED)]);
    }
    let present = |number: &usize| listed.contains(&format!("{leaf}{PART}{number}"));
    Ok((0..MOST_PARTS).take_while(present).map(|number| part(place, number)).collect())
}

pub(crate) struct Owed {
    pub(crate) arriving: u64,
    pub(crate) joining: u64,
}

pub(crate) fn owed(files: &dyn Files, place: &Path, length: u64) -> Result<Owed, Failure> {
    if matches!(files.length(place), Ok(there) if there == length) {
        return Ok(Owed { arriving: 0, joining: 0 });
    }
    let mut there = 0_u64;
    for each in parts(files, place)? {
        there = there.saturating_add(files.length(&each)?);
    }
    let joining = if there > 0 { length } else { 0 };
    Ok(Owed { arriving: length.saturating_sub(there), joining })
}

pub(crate) fn pieces(
    files: &dyn Files,
    path: &Path,
    within: &dyn Fn() -> Deadline,
    each: &mut dyn FnMut(&[u8]) -> Result<(), Failure>,
) -> Result<u64, Failure> {
    let length = files.length(path)?;
    let mut from = 0_u64;
    while from < length {
        let piece = READ_PIECE.min(length.saturating_sub(from));
        each(&files.read(path, from, piece, within())?)?;
        from = from.saturating_add(piece);
    }
    Ok(length)
}

fn sound(staging: &Staging<'_>, place: &Path, wanted: &PinnedFile<'_>) -> Result<bool, Failure> {
    let mut hashing = Hashing::default();
    pieces(staging.files, place, &|| staging.deadline(), &mut |piece| {
        hashing.add(piece);
        Ok(())
    })?;
    Ok(wanted.fits(&hashing))
}

fn heard(flow: &mut Inflow<'_>, most: u64, told: &mut Hashing) -> Result<Option<BodyEnd>, Failure> {
    flow.pour(most, &mut |piece| {
        told.add(piece);
        Ok(())
    })
}

fn discard(files: &dyn Files, held: &Staged) -> Result<Staged, Failure> {
    held.parts.iter().rev().try_for_each(|each| files.remove(each))?;
    Ok(Staged::default())
}

fn join(staging: &Staging<'_>, parts: &[PathBuf], place: &Path) -> Result<(), Failure> {
    let mut whole = staging.files.create(place)?;
    for each in parts {
        pieces(staging.files, each, &|| staging.deadline(), &mut |piece| whole.append(piece))?;
    }
    whole.seal()
}

fn folded(staging: &Staging<'_>, place: &Path, held: Staged) -> Result<Staged, Failure> {
    let joined = suffixed(place, JOINED);
    if held.parts.len() >= MOST_PARTS {
        join(staging, &held.parts, place)?;
        staging.files.rename(place, &joined)?;
        staging.tidy(place, &[])?;
    } else if held.parts.first() != Some(&joined) {
        return Ok(held);
    }
    let first = part(place, 0);
    staging.files.rename(&joined, &first)?;
    Ok(Staged { parts: vec![first], ..held })
}

impl Staging<'_> {
    pub(crate) fn deadline(&self) -> Deadline {
        Deadline::within(self.clock, self.patience)
    }

    fn gathered(&self, place: &Path, wanted: &PinnedFile<'_>) -> Result<Staged, Failure> {
        let mut held = Staged { parts: parts(self.files, place)?, ..Staged::default() };
        self.tidy(place, &held.parts)?;
        for each in &held.parts {
            let hashing = &mut held.hashing;
            let length = pieces(self.files, each, &|| self.deadline(), &mut |piece| {
                hashing.add(piece);
                Ok(())
            })?;
            held.length = held.length.saturating_add(length);
        }
        if held.length > wanted.length { discard(self.files, &held) } else { folded(self, place, held) }
    }

    fn asked(&self, wanted: &PinnedFile<'_>, from: u64) -> Result<Sending, Unfetched> {
        let mut address = wanted.address.to_owned();
        for _ in 0..=MOST_MOVES {
            let asked = Download {
                address: &address,
                slice: wanted.slice,
                from,
                length: wanted.length,
                patience: self.patience,
            };
            let Arrival { answered, body } = self.transport.ask(&asked)?;
            if let Some(begins) = wanted.begins(&answered, from) {
                return Ok(Sending { begins, body });
            }
            match answered {
                Served::Whole => return Err(unfit(wanted, Marred::Unparted)),
                Served::Part { .. } => return Err(refused(wanted, PARTIAL)),
                Served::Refused(status) => return Err(refused(wanted, status)),
                Served::Missized { length, said } => return Err(unfit(wanted, Marred::Missized { length, said })),
                Served::Encoded(coding) => return Err(unfit(wanted, Marred::Encoded { coding })),
                Served::Moved(to) => address = moved(&address, &to, wanted)?,
            }
        }
        Err(Unfetched::Astray { file: wanted.name.to_owned(), to: address })
    }

    fn sent(&self, wanted: &PinnedFile<'_>, held: u64) -> Result<Sending, Unfetched> {
        match self.asked(wanted, held) {
            Err(Unfetched::Refused { status: PARTIAL | UNSATISFIABLE, .. }) if held > 0 => self.asked(wanted, 0),
            answer => answer,
        }
    }

    fn compare(&self, wanted: &PinnedFile<'_>, held: &Staged, flow: &mut Inflow<'_>) -> Result<(), Unfetched> {
        let mut told = Hashing::default();
        if let Some(ended) = heard(flow, held.length, &mut told)? {
            return Err(unfit(wanted, self.broken(ended, held, wanted)));
        }
        if told.done() == held.hashing.done() {
            return Ok(());
        }
        let ended = heard(flow, wanted.length.saturating_sub(held.length), &mut told)?;
        if wanted.fits(&told) {
            discard(self.files, held)?;
        }
        Err(unfit(wanted, ended.map_or(Marred::Mismatched, |ended| self.broken(ended, held, wanted))))
    }

    fn broken(&self, ended: BodyEnd, held: &Staged, wanted: &PinnedFile<'_>) -> Marred {
        let cut = |cause| Marred::Cut { held: held.length, length: wanted.length, cause };
        match ended {
            BodyEnd::Overlong => Marred::Overlong { length: wanted.length },
            BodyEnd::Stalled => Marred::Stalled { patience: self.patience },
            BodyEnd::Slow => Marred::Slow { patience: self.patience, least: least_in(self.patience) },
            BodyEnd::Early => cut(ENDED_EARLY.to_owned()),
            BodyEnd::Cut(cause) => cut(cause),
        }
    }

    fn arrive(
        &self,
        place: &Path,
        wanted: &PinnedFile<'_>,
        mut held: Staged,
        telling: &mut Telling<'_>,
    ) -> Result<Staged, Unfetched> {
        let Sending { begins, body } = self.sent(wanted, held.length)?;
        let mut flow = Inflow::begin(body, self.clock, self.patience);
        if begins < held.length {
            self.compare(wanted, &held, &mut flow)?;
        }
        let before = held.length;
        let fresh = part(place, held.parts.len());
        let mut draft = self.files.create(&fresh)?;
        let poured = flow.pour(wanted.length.saturating_sub(before), &mut |piece| {
            draft.append(piece)?;
            held.hashing.add(piece);
            let length = held.length.saturating_add(wide(piece.len()));
            held.length = length;
            if let Some(rate) = telling.pace.rate(self.clock, wide(piece.len())) {
                telling.progress.tell(&Arrived {
                    file: wanted.name,
                    held: length,
                    length: wanted.length,
                    rate,
                    whole: false,
                });
            }
            Ok(())
        });
        draft.seal()?;
        let poured = poured?;
        if held.length == before {
            self.files.remove(&fresh)?;
        } else {
            held.parts.push(fresh);
        }
        let ended = poured.unwrap_or_else(|| flow.surplus());
        if held.length == wanted.length && matches!(ended, BodyEnd::Early | BodyEnd::Cut(_)) {
            return Ok(held);
        }
        if matches!(ended, BodyEnd::Overlong) {
            discard(self.files, &held)?;
        }
        Err(unfit(wanted, self.broken(ended, &held, wanted)))
    }

    fn tidy(&self, place: &Path, kept: &[PathBuf]) -> Result<(), Failure> {
        let folder = place.parent().unwrap_or(place);
        let leaf = place.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
        let left = format!("{leaf}{PART}");
        let numbered = |name: &&String| {
            name.strip_prefix(&left)
                .is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
        };
        let listed = self.files.list(folder)?;
        let stray = listed.iter().filter(numbered).map(|name| folder.join(name)).filter(|path| !kept.contains(path));
        stray.rev().try_for_each(|path| self.files.remove(&path))
    }

    fn assemble(&self, place: &Path, held: &Staged) -> Result<(), Failure> {
        if let [only] = held.parts.as_slice() {
            return self.files.rename(only, place);
        }
        join(self, &held.parts, place)?;
        self.tidy(place, &[])
    }

    pub(crate) fn stage(
        &self,
        place: &Path,
        wanted: &PinnedFile<'_>,
        telling: &mut Telling<'_>,
    ) -> Result<(), Unfetched> {
        match self.files.length(place) {
            Ok(length) if length == wanted.length && sound(self, place, wanted)? => return Ok(self.tidy(place, &[])?),
            Ok(_) => self.files.remove(place)?,
            Err(Failure::Missing(_)) => {}
            Err(failure) => return Err(failure.into()),
        }
        let mut held = self.gathered(place, wanted)?;
        if held.length < wanted.length {
            held = self.arrive(place, wanted, held, telling)?;
        }
        if !wanted.fits(&held.hashing) {
            discard(self.files, &held)?;
            return Err(unfit(wanted, Marred::Mismatched));
        }
        self.assemble(place, &held)?;
        let rate = telling.pace.rated(self.clock.now());
        telling.progress.tell(&Arrived {
            file: wanted.name,
            held: wanted.length,
            length: wanted.length,
            rate,
            whole: true,
        });
        Ok(())
    }
}

struct Sending {
    begins: u64,
    body: Box<dyn Read + Send>,
}

pub(crate) struct PinnedFile<'a> {
    pub(crate) name: &'a str,
    pub(crate) address: &'a str,
    pub(crate) slice: Option<Slice>,
    pub(crate) length: u64,
    pub(crate) hash: Option<&'a str>,
}

impl PinnedFile<'_> {
    fn fits(&self, arrived: &Hashing) -> bool {
        self.hash.is_none_or(|hash| arrived.done().to_string() == hash)
    }

    fn begins(&self, answered: &Served, from: u64) -> Option<u64> {
        let whole = *answered == Served::Whole && self.slice.is_none();
        let part = *answered == Served::Part { from };
        whole.then_some(0).or_else(|| part.then_some(from))
    }
}

fn unfit(wanted: &PinnedFile<'_>, how: Marred) -> Unfetched {
    Unfetched::Marred { file: wanted.name.to_owned(), how }
}

fn refused(wanted: &PinnedFile<'_>, status: u16) -> Unfetched {
    Unfetched::Refused { file: wanted.name.to_owned(), status }
}

fn moved(from: &str, to: &str, wanted: &PinnedFile<'_>) -> Result<String, Unfetched> {
    if to.starts_with(SCHEME) {
        return Ok(to.to_owned());
    }
    let rest = from.strip_prefix(SCHEME).unwrap_or(from);
    let host = rest.split('/').next().unwrap_or(rest);
    if to.starts_with('/') && !to.starts_with("//") {
        return Ok(format!("{SCHEME}{host}{to}"));
    }
    Err(Unfetched::Astray { file: wanted.name.to_owned(), to: to.to_owned() })
}
