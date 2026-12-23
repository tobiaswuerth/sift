use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::Hashing;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_model::offered::FilePin;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::inflow::{BodyEnd, Inflow, least_in};
use crate::progress::{Arrived, Onlooker, Rate};
use crate::transport::{Arrival, Download, SECURE, Served, Transport};
use crate::unfetched::{Marred, Unfetched};

const PART: &str = ".part";
const JOINED: &str = ".joined";
const READ_PIECE: u64 = 8 << 20;
pub(crate) const MOST_MOVES: usize = 5;
const PARTIAL: u16 = 206;
const UNSATISFIABLE: u16 = 416;
pub const MOST_PARTS: usize = 1 << 8;
const ENDED_EARLY: &str = "the server ended its answer early";

pub(crate) struct Staging<'a> {
    pub(crate) files: &'a dyn Files,
    pub(crate) transport: &'a dyn Transport,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) patience: Duration,
}

pub(crate) struct Telling<'a> {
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

pub(crate) fn owed(files: &dyn Files, place: &Path, pin: &FilePin) -> Result<Owed, Failure> {
    if matches!(files.length(place), Ok(length) if length == pin.length) {
        return Ok(Owed { arriving: 0, joining: 0 });
    }
    let mut there = 0_u64;
    for each in parts(files, place)? {
        there = there.saturating_add(files.length(&each)?);
    }
    let joining = if there > 0 { pin.length } else { 0 };
    Ok(Owed { arriving: pin.length.saturating_sub(there), joining })
}

fn pieces(
    staging: &Staging<'_>,
    path: &Path,
    each: &mut dyn FnMut(&[u8]) -> Result<(), Failure>,
) -> Result<u64, Failure> {
    let length = staging.files.length(path)?;
    let mut from = 0_u64;
    while from < length {
        let piece = READ_PIECE.min(length.saturating_sub(from));
        each(&staging.files.read(path, from, piece, staging.deadline())?)?;
        from = from.saturating_add(piece);
    }
    Ok(length)
}

fn sound(staging: &Staging<'_>, place: &Path, pin: &FilePin) -> Result<bool, Failure> {
    let mut hashing = Hashing::default();
    pieces(staging, place, &mut |piece| {
        hashing.add(piece);
        Ok(())
    })?;
    Ok(hashing.done().to_string() == pin.hash)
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
        pieces(staging, each, &mut |piece| whole.append(piece))?;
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
    fn deadline(&self) -> Deadline {
        Deadline::within(self.clock, self.patience)
    }

    fn gathered(&self, place: &Path, pin: &FilePin) -> Result<Staged, Failure> {
        let mut held = Staged { parts: parts(self.files, place)?, ..Staged::default() };
        self.tidy(place, &held.parts)?;
        for each in &held.parts {
            let hashing = &mut held.hashing;
            let length = pieces(self, each, &mut |piece| {
                hashing.add(piece);
                Ok(())
            })?;
            held.length = held.length.saturating_add(length);
        }
        if held.length > pin.length { discard(self.files, &held) } else { folded(self, place, held) }
    }

    fn asked(&self, wanted: &PinnedFile<'_>, from: u64) -> Result<Sending, Unfetched> {
        let pin = wanted.pin;
        let mut address = wanted.address.to_owned();
        for _ in 0..=MOST_MOVES {
            let asked = Download { address: &address, from, length: pin.length, patience: self.patience };
            let Arrival { answered, body } = self.transport.ask(&asked)?;
            match answered {
                Served::Whole => return Ok(Sending { begins: 0, body }),
                Served::Part { from: begins } if begins == from => return Ok(Sending { begins, body }),
                Served::Part { .. } => return Err(refused(pin, PARTIAL)),
                Served::Refused(status) => return Err(refused(pin, status)),
                Served::Missized { said } => return Err(unfit(pin, Marred::Missized { length: pin.length, said })),
                Served::Encoded(coding) => return Err(unfit(pin, Marred::Encoded { coding })),
                Served::Moved(to) => address = moved(&address, &to, pin)?,
            }
        }
        Err(Unfetched::Astray { file: pin.name.to_owned(), to: address })
    }

    fn sent(&self, wanted: &PinnedFile<'_>, held: u64) -> Result<Sending, Unfetched> {
        match self.asked(wanted, held) {
            Err(Unfetched::Refused { status: PARTIAL | UNSATISFIABLE, .. }) if held > 0 => self.asked(wanted, 0),
            answer => answer,
        }
    }

    fn compare(&self, pin: &FilePin, held: &Staged, flow: &mut Inflow<'_>) -> Result<(), Unfetched> {
        let mut told = Hashing::default();
        if let Some(ended) = heard(flow, held.length, &mut told)? {
            return Err(unfit(pin, self.broken(ended, held, pin)));
        }
        if told.done() == held.hashing.done() {
            return Ok(());
        }
        let ended = heard(flow, pin.length.saturating_sub(held.length), &mut told)?;
        if told.done().to_string() == pin.hash {
            discard(self.files, held)?;
        }
        Err(unfit(pin, ended.map_or(Marred::Mismatched, |ended| self.broken(ended, held, pin))))
    }

    fn broken(&self, ended: BodyEnd, held: &Staged, pin: &FilePin) -> Marred {
        let cut = |cause| Marred::Cut { held: held.length, length: pin.length, cause };
        match ended {
            BodyEnd::Overlong => Marred::Overlong { length: pin.length },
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
        let pin = wanted.pin;
        let Sending { begins, body } = self.sent(wanted, held.length)?;
        let mut flow = Inflow::begin(body, self.clock, self.patience);
        if begins < held.length {
            self.compare(pin, &held, &mut flow)?;
        }
        let before = held.length;
        let fresh = part(place, held.parts.len());
        let mut draft = self.files.create(&fresh)?;
        let poured = flow.pour(pin.length.saturating_sub(before), &mut |piece| {
            draft.append(piece)?;
            held.hashing.add(piece);
            let length = held.length.saturating_add(wide(piece.len()));
            held.length = length;
            if let Some(rate) = telling.pace.rate(self.clock, wide(piece.len())) {
                telling.progress.tell(&Arrived {
                    file: pin.name,
                    held: length,
                    length: pin.length,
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
        if held.length == pin.length && matches!(ended, BodyEnd::Early | BodyEnd::Cut(_)) {
            return Ok(held);
        }
        if matches!(ended, BodyEnd::Overlong) {
            discard(self.files, &held)?;
        }
        Err(unfit(pin, self.broken(ended, &held, pin)))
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
        folder: &Path,
        wanted: &PinnedFile<'_>,
        telling: &mut Telling<'_>,
    ) -> Result<(), Unfetched> {
        let pin = wanted.pin;
        let place = folder.join(pin.name);
        match self.files.length(&place) {
            Ok(length) if length == pin.length && sound(self, &place, pin)? => return Ok(self.tidy(&place, &[])?),
            Ok(_) => self.files.remove(&place)?,
            Err(Failure::Missing(_)) => {}
            Err(failure) => return Err(failure.into()),
        }
        let mut held = self.gathered(&place, pin)?;
        if held.length < pin.length {
            held = self.arrive(&place, wanted, held, telling)?;
        }
        if held.hashing.done().to_string() != pin.hash {
            discard(self.files, &held)?;
            return Err(unfit(pin, Marred::Mismatched));
        }
        self.assemble(&place, &held)?;
        let rate = telling.pace.rated(self.clock.now());
        telling.progress.tell(&Arrived { file: pin.name, held: pin.length, length: pin.length, rate, whole: true });
        Ok(())
    }
}

struct Sending {
    begins: u64,
    body: Box<dyn Read + Send>,
}

pub(crate) struct PinnedFile<'a> {
    pub(crate) address: &'a str,
    pub(crate) pin: &'a FilePin,
}

fn unfit(pin: &FilePin, how: Marred) -> Unfetched {
    Unfetched::Marred { file: pin.name.to_owned(), how }
}

fn refused(pin: &FilePin, status: u16) -> Unfetched {
    Unfetched::Refused { file: pin.name.to_owned(), status }
}

fn moved(from: &str, to: &str, pin: &FilePin) -> Result<String, Unfetched> {
    if to.starts_with(SECURE) {
        return Ok(to.to_owned());
    }
    let rest = from.strip_prefix(SECURE).unwrap_or(from);
    let host = rest.split('/').next().unwrap_or(rest);
    if to.starts_with('/') && !to.starts_with("//") {
        return Ok(format!("{SECURE}{host}{to}"));
    }
    Err(Unfetched::Astray { file: pin.name.to_owned(), to: to.to_owned() })
}
