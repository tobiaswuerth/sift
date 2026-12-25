use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::num::{far, thin};
use sift_core::time::Clock;
use sift_engine::config::{Config, ModelChoice, Origin, Remote, Secret, WorkerAt};
use sift_engine::door::{DOOR, announce, found};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home};
use sift_engine::tuning::{Readable, Tuning};
use sift_model::libraries::ModelRoute;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

use crate::rig::Tested;

const ROUNDS: u64 = 300;
const MOST_BYTES: usize = 120;
const SEED: u64 = 0x5eed_c0de;

const PIECES: &[&str] = &[
    "[",
    "]",
    "{",
    "}",
    "\"",
    "'",
    "=",
    ",",
    ".",
    "#",
    "true",
    "-1",
    "1e999",
    "1979-05-27",
    "\"\"",
    "[model]",
    "[reading]",
    "[collections]",
    "[collections.notes]",
    "[[collections]]",
    "package",
    "worker",
    "idle_minutes",
    "memory_mib",
    "threads",
    "pdf",
    "folder",
    "remote",
    "token",
    "collection",
    "con",
    "\"a@b\"",
    "\"@\"",
    "\"\\u0000\"",
    "\"\u{202e}\"",
    "\"../x\"",
    "A",
    "\n",
    "\r\n",
    " ",
];

const BASES: &[&str] = &[
    "",
    "[model]\npackage = \"m\"\nworker = \"t@h:1\"\nidle_minutes = 3\n[door]\nlisten = \"0.0.0.0:1\"\n",
    "[collections.notes]\nfolder = \"data\"\n[collections.team]\nremote = \"h:1\"\ntoken = \"t\"\n",
    "# mine\n[reading]\npdf = false\nmemory_mib = 128\n[runtime]\ndevice = \"cpu\"\n",
    "model = { package = \"m\" }\ncollections = { a = { folder = \"x\" } }\n",
    "reading.word = false\n[collections]\na = { folder = \"x\" }\n",
];

const TEXTS: &[&str] = &[
    "x",
    "models/small",
    "a b",
    "q\"uote",
    "back\\slash",
    "tab\there",
    "new\nline",
    "\u{fc}\u{6f22}",
    "'",
    "# [x]",
    "'''",
];
const NAMES: &[&str] = &["a", "notes", "far", "z-1"];
const MOST_MINUTES: u64 = 24 * 60;
const MOST_SECONDS: u64 = 60 * 60;
const LEAST_MIB: u64 = 64;
const MOST_MIB: u64 = 64 << 10;
const MOST_THREADS: u64 = 1_024;

fn at(seeded: &mut Seeded, bound: usize) -> usize {
    usize::try_from(seeded.below(u64::try_from(bound).unwrap_or(1))).unwrap_or(0)
}

fn hostile(seeded: &mut Seeded) -> Vec<u8> {
    if seeded.below(8) == 0 {
        let count = at(seeded, MOST_BYTES);
        return seeded.bytes(count);
    }
    let mut bytes = BASES.get(at(seeded, BASES.len())).copied().unwrap_or("").as_bytes().to_vec();
    for _ in 0..seeded.below(4) {
        let place = at(seeded, bytes.len().saturating_add(1));
        match seeded.below(3) {
            0 => bytes.truncate(place),
            1 => {
                let piece = PIECES.get(at(seeded, PIECES.len())).copied().unwrap_or("[");
                bytes.splice(place..place, piece.bytes());
            }
            _ => {
                let flipped = seeded.bytes(1);
                bytes.splice(place..place.saturating_add(1).min(bytes.len()), flipped);
            }
        }
    }
    bytes
}

fn picked(seeded: &mut Seeded, pool: &[&str]) -> String {
    pool.get(at(seeded, pool.len())).copied().unwrap_or("x").to_owned()
}

fn chosen<T>(seeded: &mut Seeded, make: impl FnOnce(&mut Seeded) -> T) -> Option<T> {
    (seeded.below(2) == 0).then(|| make(seeded))
}

fn choice(seeded: &mut Seeded) -> ModelChoice {
    let without = if seeded.below(2) == 0 { ModelChoice::Open } else { ModelChoice::Without };
    folder(seeded).map_or(without, ModelChoice::Package)
}

fn folder(seeded: &mut Seeded) -> Option<PathBuf> {
    chosen(seeded, |seeded| PathBuf::from(picked(seeded, TEXTS)))
}

fn worker(seeded: &mut Seeded) -> Option<WorkerAt> {
    chosen(seeded, |seeded| WorkerAt { token: Secret::new(picked(seeded, TEXTS)), address: picked(seeded, TEXTS) })
}

fn origin(seeded: &mut Seeded) -> Origin {
    if seeded.below(2) == 0 {
        return Origin::Folder(PathBuf::from(picked(seeded, TEXTS)));
    }
    let token = Secret::new(picked(seeded, TEXTS));
    Origin::Remote(Remote {
        address: picked(seeded, TEXTS),
        token,
        collection: picked(seeded, NAMES),
        certificate: None,
    })
}

fn route(seeded: &mut Seeded) -> ModelRoute {
    match seeded.below(3) {
        0 => ModelRoute::TensorRt,
        1 => ModelRoute::Rtx,
        _ => ModelRoute::Cpu,
    }
}

fn tuning(seeded: &mut Seeded) -> Tuning {
    let mut tuning = Tuning::default();
    if seeded.below(2) == 0 {
        tuning.model_idle = Duration::from_mins(seeded.below(MOST_MINUTES).saturating_add(1));
        tuning.engine_idle = Duration::from_mins(seeded.below(MOST_MINUTES).saturating_add(1));
        tuning.file_patience = Duration::from_secs(seeded.below(MOST_SECONDS).saturating_add(1));
        tuning.convert_memory =
            seeded.below(MOST_MIB.saturating_sub(LEAST_MIB).saturating_add(1)).saturating_add(LEAST_MIB) << 20;
    }
    for readable in Readable::EVERY {
        if seeded.below(4) == 0 {
            tuning.unread.leave(readable);
        }
    }
    tuning
}

fn generated(seeded: &mut Seeded) -> Config {
    let mut config = Config {
        model: choice(seeded),
        worker: worker(seeded),
        ranker: choice(seeded),
        ranker_worker: worker(seeded),
        reader_worker: worker(seeded),
        listen: chosen(seeded, |seeded| picked(seeded, TEXTS)),
        runtime: folder(seeded),
        route: chosen(seeded, route),
        threads: chosen(seeded, |seeded| NonZeroU32::MIN.saturating_add(thin(far(seeded.below(MOST_THREADS))))),
        tuning: tuning(seeded),
        ..Config::default()
    };
    for _ in 0..seeded.below(4) {
        let name = picked(seeded, NAMES);
        config.collections.insert(name, origin(seeded));
    }
    config
}

fn home() -> Home {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    Home::new(std::path::Path::new("hostile-home"), Arc::new(Memory::from(Arc::clone(&clock))), clock)
}

fn assert_written(home: &Home, config: &Config) -> Tested {
    home.write(config)?;
    assert_eq!(&home.read()?, config);
    Ok(())
}

#[test]
fn hostile_configuration_is_refused() -> Tested {
    let mut seeded = Seeded::new(SEED);
    let home = home();
    let (mut read, mut refused) = (0_u32, 0_u32);
    for _ in 0..ROUNDS {
        let written = hostile(&mut seeded);
        home.put(CONFIG, &written)?;
        home.put(DOOR, &hostile(&mut seeded))?;
        match home.read() {
            Ok(config) => {
                home.write(&config)?;
                assert_eq!(home.read()?, config);
                assert_written(&home, &generated(&mut seeded))?;
                read += 1;
            }
            Err(Fault::Failed(reason) | Fault::Refused(reason) | Fault::Misasked(reason)) => {
                assert!(reason.contains("sift.toml"), "{reason}");
                refused += 1;
            }
            Err(Fault::Unreachable(reason)) => return Err(reason.into()),
        }
        if let Some(door) = found(&home) {
            announce(&home, &door)?;
            assert_eq!(found(&home), Some(door));
        }
    }
    assert!(read > 0 && refused > 0, "{read} read, {refused} refused");
    Ok(())
}

#[test]
fn whatever_is_written_over_what_was_written_reads_back_the_same() -> Tested {
    let mut seeded = Seeded::new(SEED);
    let home = home();
    for _ in 0..ROUNDS {
        assert_written(&home, &generated(&mut seeded))?;
    }
    Ok(())
}
