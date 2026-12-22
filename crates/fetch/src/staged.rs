use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::Hashing;
use sift_core::num::{far, wide};
use sift_core::time::{Clock, Deadline};
use sift_model::offered::FilePin;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files};

use crate::progress::{Arrived, Onlooker, Rate};
use crate::transport::{Arrival, Download, SECURE, Served, Transport};
use crate::unfetched::{Marred, Unfetched};

const PART: &str = ".part";
const BODY_PIECE: usize = 64 << 10;
const READ_PIECE: u64 = 8 << 20;
pub(crate) const MOST_MOVES: usize = 5;
const PARTIAL: u16 = 206;
pub const MOST_PARTS: usize = 1 << 8;
const LEAST_A_SECOND: u64 = 2 << 10;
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

enum BodyEnd {
    Whole,
    Cut(String),
    Stalled,
    Slow,
    Overlong,
}

fn part(place: &Path, number: usize) -> PathBuf {
    let mut name = place.as_os_str().to_owned();
    name.push(format!("{PART}{number}"));
    PathBuf::from(name)
}

fn parts(files: &dyn Files, place: &Path) -> Result<Vec<PathBuf>, Failure> {
    let listed = files.list(place.parent().unwrap_or(place))?;
    let leaf = place.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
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

impl Staging<'_> {
    fn deadline(&self) -> Deadline {
        Deadline::within(self.clock, self.patience)
    }

    fn discard(&self, held: &Staged) -> Result<Staged, Failure> {
        held.parts.iter().rev().try_for_each(|each| self.files.remove(each))?;
        Ok(Staged::default())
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
        let spent = held.length > pin.length || held.parts.len() >= MOST_PARTS;
        if spent { self.discard(&held) } else { Ok(held) }
    }

    fn asked(&self, address: &str, pin: &FilePin, from: u64) -> Result<Sending, Unfetched> {
        let mut address = address.to_owned();
        for _ in 0..=MOST_MOVES {
            let asked = Download { address: &address, from, length: pin.length, patience: self.patience };
            let Arrival { answered, body } = self
                .transport
                .ask(&asked)
                .map_err(|unreached| Unfetched::Unreached { host: unreached.host, cause: unreached.cause })?;
            match answered {
                Served::Whole => return Ok(Sending { from: None, body }),
                Served::Part { from: sent } => return Ok(Sending { from: Some(sent), body }),
                Served::Refused(status) => return Err(Unfetched::Refused { file: pin.name.to_owned(), status }),
                Served::Missized { said } => return Err(unfit(pin, Marred::Missized { length: pin.length, said })),
                Served::Encoded(coding) => return Err(unfit(pin, Marred::Encoded { coding })),
                Served::Moved(to) => address = moved(&address, &to, pin)?,
            }
        }
        Err(Unfetched::Astray { file: pin.name.to_owned(), to: address })
    }

    fn taken(&self, pin: &FilePin, flow: &mut Inflow<'_>, telling: &mut Telling<'_>) -> Result<BodyEnd, Failure> {
        let mut piece = vec![0_u8; BODY_PIECE];
        loop {
            let count = match flow.body.read(&mut piece) {
                Ok(0) => return Ok(BodyEnd::Whole),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::TimedOut => return Ok(BodyEnd::Stalled),
                Err(error) => return Ok(BodyEnd::Cut(error.to_string())),
            };
            let slow = flow.pace.lags(self.clock, self.patience, wide(count));
            let passed = flow.passing.min(wide(count));
            flow.passing = flow.passing.saturating_sub(passed);
            if !self.kept(pin, flow, piece.get(far(passed)..count).unwrap_or_default(), telling)? {
                return Ok(BodyEnd::Overlong);
            }
            if slow {
                return Ok(BodyEnd::Slow);
            }
        }
    }

    fn kept(
        &self,
        pin: &FilePin,
        flow: &mut Inflow<'_>,
        arrived: &[u8],
        telling: &mut Telling<'_>,
    ) -> Result<bool, Failure> {
        let length = flow.held.length.checked_add(wide(arrived.len())).filter(|length| *length <= pin.length);
        let Some(length) = length else { return Ok(false) };
        if arrived.is_empty() {
            return Ok(true);
        }
        flow.draft.append(arrived)?;
        flow.held.hashing.add(arrived);
        flow.held.length = length;
        if let Some(rate) = telling.pace.rate(self.clock, wide(arrived.len())) {
            telling.progress.tell(&Arrived { file: pin.name, held: length, length: pin.length, rate, whole: false });
        }
        Ok(true)
    }

    fn arrive(
        &self,
        place: &Path,
        wanted: &PinnedFile<'_>,
        held: Staged,
        telling: &mut Telling<'_>,
    ) -> Result<Staged, Unfetched> {
        let pin = wanted.pin;
        let reached = self.asked(wanted.address, pin, held.length)?;
        let passing = match reached.from {
            Some(from) if from == held.length => 0,
            Some(_) => return Err(Unfetched::Refused { file: pin.name.to_owned(), status: PARTIAL }),
            None => held.length,
        };
        let before = held.length;
        let fresh = part(place, held.parts.len());
        let draft = self.files.create(&fresh)?;
        let least = LEAST_A_SECOND.saturating_mul(self.patience.as_secs());
        let bringing = BodyPace { span: self.deadline(), brought: 0, least };
        let mut flow = Inflow { body: reached.body, draft, held, passing, pace: bringing };
        let ended = self.taken(pin, &mut flow, telling);
        let Inflow { draft: written, held: mut now, .. } = flow;
        written.seal()?;
        let ended = ended?;
        if now.length == before {
            self.files.remove(&fresh)?;
        } else {
            now.parts.push(fresh);
        }
        let marred = |how: Marred| Unfetched::Marred { file: pin.name.to_owned(), how };
        let cause = match ended {
            BodyEnd::Overlong => {
                self.discard(&now)?;
                return Err(marred(Marred::Overlong { length: pin.length }));
            }
            BodyEnd::Stalled => return Err(marred(Marred::Stalled { patience: self.patience })),
            BodyEnd::Slow => return Err(marred(Marred::Slow { patience: self.patience, least })),
            BodyEnd::Whole => ENDED_EARLY.to_owned(),
            BodyEnd::Cut(cause) => cause,
        };
        if now.length == pin.length {
            return Ok(now);
        }
        Err(marred(Marred::Cut { held: now.length, length: pin.length, cause }))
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
        let mut whole = self.files.create(place)?;
        for each in &held.parts {
            pieces(self, each, &mut |piece| whole.append(piece))?;
        }
        whole.seal()?;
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
            self.discard(&held)?;
            return Err(Unfetched::Marred { file: pin.name.to_owned(), how: Marred::Mismatched });
        }
        self.assemble(&place, &held)?;
        let rate = telling.pace.rated(self.clock.now());
        telling.progress.tell(&Arrived { file: pin.name, held: pin.length, length: pin.length, rate, whole: true });
        Ok(())
    }
}

struct Sending {
    from: Option<u64>,
    body: Box<dyn Read + Send>,
}

struct Inflow<'a> {
    body: Box<dyn Read + Send + 'a>,
    draft: Box<dyn Draft>,
    held: Staged,
    passing: u64,
    pace: BodyPace,
}

struct BodyPace {
    span: Deadline,
    brought: u64,
    least: u64,
}

impl BodyPace {
    fn lags(&mut self, clock: &dyn Clock, patience: Duration, count: u64) -> bool {
        self.brought = self.brought.saturating_add(count);
        if !self.span.passed(clock) {
            return false;
        }
        let slow = self.brought < self.least;
        self.span = Deadline::within(clock, patience);
        self.brought = 0;
        slow
    }
}

pub(crate) struct PinnedFile<'a> {
    pub(crate) address: &'a str,
    pub(crate) pin: &'a FilePin,
}

fn unfit(pin: &FilePin, how: Marred) -> Unfetched {
    Unfetched::Marred { file: pin.name.to_owned(), how }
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
