use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Arrival, Download, Hurdle, Served, Transport, Unreached};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, settle_move};
use sift_testkit::seeded::Seeded;

use crate::support::{Stocked, Tried, broken_after, fetched, opens_at, replied, stocked};

const CASES: u64 = 200;

struct Villain {
    random: Mutex<Seeded>,
    contents: Vec<Served>,
    bytes: Vec<Vec<u8>>,
    names: Vec<String>,
    spite: u64,
}

impl Villain {
    fn honest(&self, asked: &Download<'_>) -> Vec<u8> {
        let place = self.names.iter().position(|name| asked.address.ends_with(&format!("/{name}")));
        let bytes = place.and_then(|place| self.bytes.get(place)).cloned().unwrap_or_default();
        bytes.into_iter().skip(usize::try_from(asked.from).unwrap_or(usize::MAX)).collect()
    }

    fn twisted(random: &mut Seeded, mut bytes: Vec<u8>) -> Vec<u8> {
        match random.below(4) {
            0 => bytes.truncate(
                usize::try_from(random.below(u64::try_from(bytes.len()).unwrap_or(0).saturating_add(1))).unwrap_or(0),
            ),
            1 => bytes.extend(random.bytes(9)),
            2 => {
                if let Some(byte) = bytes.first_mut() {
                    *byte ^= 0x40;
                }
            }
            _ => {
                let count = random.below(200);
                bytes = random.bytes(usize::try_from(count).unwrap_or(0));
            }
        }
        bytes
    }

    fn lie(&self, random: &mut Seeded, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let honest = self.honest(asked);
        match random.below(6) {
            0 => Err(Unreached { hurdle: Hurdle::Network, host: "example.org".to_owned(), cause: "gone".to_owned() }),
            1 => Ok(replied(self.status(random, asked), Self::twisted(random, honest))),
            2 => Ok(broken_after(Self::twisted(random, honest), io::ErrorKind::TimedOut, "slow")),
            3 => Ok(broken_after(Self::twisted(random, honest), io::ErrorKind::ConnectionReset, "reset")),
            _ => Ok(replied(self.status(random, asked), honest)),
        }
    }

    fn status(&self, random: &mut Seeded, asked: &Download<'_>) -> Served {
        let drawn = usize::try_from(random.below(u64::try_from(self.contents.len()).unwrap_or(1))).unwrap_or(0);
        match self.contents.get(drawn) {
            Some(Served::Part { .. }) => Served::Part { from: asked.from.saturating_add(random.below(2)) },
            Some(other) => other.clone(),
            None => Served::Whole,
        }
    }
}

impl Transport for Villain {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let mut random = locked(&self.random);
        if random.below(self.spite) == 0 {
            return self.lie(&mut random, asked);
        }
        let served = if asked.from == 0 { Served::Whole } else { Served::Part { from: asked.from } };
        Ok(replied(served, self.honest(asked)))
    }
}

fn villain(stock: &Stocked, seed: u64, spite: u64) -> Tried<Villain> {
    let names = stock.names();
    let bytes = names.iter().map(|name| stock.depot.bytes(name)).collect::<io::Result<Vec<_>>>()?;
    let moved = |to: &str| Served::Moved(to.to_owned());
    let contents = vec![
        Served::Whole,
        Served::Part { from: 0 },
        Served::Refused(404),
        Served::Refused(500),
        moved("https://mirror.example.org/x"),
        moved("/x"),
        moved("http://example.org/x"),
        moved(""),
    ];
    Ok(Villain { random: Mutex::new(Seeded::new(seed)), contents, bytes, names, spite })
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Blow {
    Crash(u64),
    Refuse(u64),
}

struct FolderMove {
    from: PathBuf,
    to: PathBuf,
}

pub(crate) struct Foldered {
    pub(crate) memory: Memory,
    blow: Option<Blow>,
    moved: Mutex<Vec<FolderMove>>,
}

pub(crate) const fn unharmed(memory: Memory) -> Foldered {
    Foldered { memory, blow: None, moved: Mutex::new(Vec::new()) }
}

pub(crate) fn harmed(memory: Memory, blow: Blow) -> Foldered {
    match blow {
        Blow::Crash(at) => memory.faults.crash_at(at),
        Blow::Refuse(at) => memory.faults.refuse_at(at),
    }
    Foldered { memory, blow: Some(blow), moved: Mutex::default() }
}

impl Space for Foldered {}

impl Files for Foldered {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.memory.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.memory.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.memory.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        let inside: Vec<PathBuf> =
            self.memory.faults.paths().into_iter().filter(|path| path.starts_with(from)).collect();
        let next = self.memory.faults.changes();
        let within = |at: u64| at > next && at < next.saturating_add(wide(inside.len()));
        match self.blow {
            Some(Blow::Crash(at)) if within(at) => self.memory.faults.crash_at(next),
            Some(Blow::Refuse(at)) if within(at) => self.memory.faults.refuse_at(next),
            Some(_) | None => {}
        }
        inside.iter().try_for_each(|path| {
            let rest = path.strip_prefix(from).unwrap_or(path);
            let target = if rest.as_os_str().is_empty() { to.to_owned() } else { to.join(rest) };
            self.memory.rename(path, &target)
        })?;
        if inside.iter().any(|path| path != from) {
            locked(&self.moved).push(FolderMove { from: from.to_owned(), to: to.to_owned() });
        }
        Ok(())
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.memory.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.memory.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.memory.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.memory.settle(folder)?;
        for FolderMove { from, to } in locked(&self.moved).extract_if(.., |moved| moved.to.parent() == Some(folder)) {
            settle_move(&self.memory.faults, &from, &to);
        }
        Ok(())
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.memory.erase(folder)
    }
}

pub(crate) struct Judged {
    pub(crate) faults: Vec<String>,
    pub(crate) succeeded: bool,
}

pub(crate) fn judged(stock: &Stocked, server: &dyn Transport) -> Judged {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&stock.clock);
    let memory = unharmed(Memory::from(clock));
    let mut faults = Vec::new();
    let mut succeeded = false;
    for round in 0..2 {
        let outcome = fetched(&stock.fetching_over(server, &memory), &stock.entry(), &mut Silent);
        succeeded |= outcome.is_ok();
        if outcome.is_ok_and(|placed| !opens_at(stock, &memory, &placed)) {
            faults.push(format!("round {round}: a placed package does not open"));
        }
        faults.extend(left_behind(stock, &memory));
    }
    Judged { faults, succeeded }
}

fn left_behind(stock: &Stocked, memory: &Foldered) -> Vec<String> {
    let paths: Vec<PathBuf> = memory.memory.faults.paths();
    let placed = paths.iter().any(|path| path.starts_with(stock.place()));
    let mut faults = Vec::new();
    if placed && !opens_at(stock, memory, &stock.place()) {
        faults.push("something lies under packages that does not open".to_owned());
    }
    for path in paths.iter().filter(|path| path.starts_with(stock.stage())) {
        let inside = path.strip_prefix(stock.stage()).unwrap_or(path);
        let leaf = inside.to_string_lossy().replace('\\', "/");
        let name = leaf.split_once(".part").map_or(leaf.as_str(), |(name, _)| name);
        let pin = stock.entry().files.iter().find(|pin| pin.name == name).map(|pin| pin.length);
        if memory.length(path).ok() > pin {
            faults.push(format!("{leaf} is longer than its pin"));
        }
    }
    faults
}

#[test]
fn hostile_servers_are_cut_off_or_refused() -> Tried<()> {
    let stock = stocked()?;
    let mut draws = Seeded::new(0x6674_0001);
    let mut faults = Vec::new();
    let mut succeeded = 0_u64;
    for case in 0..CASES {
        let spite = draws.below(12).saturating_add(1);
        let server = villain(&stock, draws.draw(), spite)?;
        let judged = judged(&stock, &server);
        succeeded += u64::from(judged.succeeded);
        faults.extend(judged.faults.into_iter().map(|fault| format!("case {case}: {fault}")));
    }
    assert_eq!(faults, Vec::<String>::new());
    assert!(succeeded > 0 && succeeded < CASES, "{succeeded} of {CASES} cases succeeded");
    Ok(())
}
