use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::engines::prepared_engines;
use sift_model::libraries::{ModelRoute, RTX_PROVIDER_FILE};
use sift_model::prepared_record::{
    LoadAsked, MOST_PREPARED_RECORD, PREPARED_RECORD, PreparedFor, PreparedFound, PreparedRecord, PreparingDone,
    READ_AT_EACH_LOAD, libraries_hash, prepared_found, preparing_left,
};
use sift_model::supplied::supplied;
use sift_store::failure::Failure;
use sift_store::files::{Files, clear};
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, bytes_read, refuse_a_read};
use sift_testkit::seeded::Seeded;

use crate::parts::Tested;

const PLACE: &str = "engines/rtx/fictional-gpu-9000/0";
const CONTEXT: &str = "step/context.onnx";
const ENGINE: &str = "step/first.engine";
const KERNELS: &str = "step/first";
const SEEDS: u64 = 400;
const TOOK: Duration = Duration::from_millis(42_500);

fn at(name: &str) -> PathBuf {
    Path::new(PLACE).join(name)
}

fn long() -> Vec<u8> {
    vec![7; usize::try_from(READ_AT_EACH_LOAD).unwrap_or(0).saturating_add(1)]
}

fn asked() -> PreparedFor {
    PreparedFor {
        device: "Fictional GPU 9000 with the driver 610.5".to_owned(),
        libraries: ContentHash::of(b"libraries"),
        package: ContentHash::of(b"package"),
        shapes: ContentHash::of(b"shapes"),
    }
}

struct Prepared {
    files: Memory,
    deadline: Deadline,
}

impl Prepared {
    fn new() -> Result<Self, Failure> {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
        let prepared = Self { files: Memory::from(clock), deadline };
        prepared.files.write(&at(CONTEXT), b"a context")?;
        prepared.files.write(&at(ENGINE), &long())?;
        prepared.files.write(&at(KERNELS), b"kernels")?;
        Ok(prepared)
    }

    fn record(&self) -> Result<PreparedRecord, Failure> {
        PreparedRecord::of(
            &self.files,
            Path::new(PLACE),
            PreparingDone { made_for: asked(), took: TOOK },
            self.deadline,
        )
    }

    fn recorded() -> Result<Self, Failure> {
        let prepared = Self::new()?;
        prepared.record()?.keep(&prepared.files, Path::new(PLACE))?;
        Ok(prepared)
    }

    fn found(&self, asked: &PreparedFor) -> Result<PreparedFound, Failure> {
        prepared_found(&self.files, Path::new(PLACE), asked, self.deadline)
    }

    fn altered(&self, name: &str, bytes: &[u8]) -> Result<(), Failure> {
        clear(&self.files, &at(name))?;
        self.files.write(&at(name), bytes)
    }

    fn amiss(&self) -> Result<Option<String>, Failure> {
        Ok(if let PreparedFound::Amiss(why) = self.found(&asked())? { Some(why) } else { None })
    }
}

#[test]
fn what_was_prepared_is_kept_apart_for_each_kind_of_card() {
    let folder = |card| prepared_engines(Path::new("package"), card);
    assert_eq!(
        folder("Fictional GPU 9000"),
        Path::new("package").join("engines").join("rtx").join("fictional-gpu-9000")
    );
    assert_ne!(folder("Fictional GPU 9000"), folder("Fictional GPU 9000 Ti"));
}

#[test]
fn a_folder_that_holds_nothing_is_told_apart_from_one_whose_preparing_was_cut_off() -> Tested {
    let prepared = Prepared::new()?;
    assert_eq!(prepared.amiss()?.as_deref(), Some("preparing it had not been finished"));
    prepared.files.erase(Path::new(PLACE))?;
    assert_eq!(prepared.found(&asked())?, PreparedFound::Nothing);
    Ok(())
}

#[test]
fn what_lies_as_it_was_recorded_is_whole_and_the_kernels_may_change() -> Tested {
    let prepared = Prepared::recorded()?;
    prepared.altered(KERNELS, b"more kernels than before")?;
    prepared.files.write(&at("step/second"), b"kernels of another shape")?;
    let PreparedFound::Whole(record) = prepared.found(&asked())? else { return Err("not whole".into()) };
    assert_eq!(record.altered(&prepared.files, Path::new(PLACE), prepared.deadline)?, None);
    Ok(())
}

#[test]
fn what_was_prepared_for_another_driver_card_library_model_or_shape_is_amiss_and_the_record_says_which() -> Tested {
    let prepared = Prepared::recorded()?;
    let other = ContentHash::of(b"other");
    let named = |device: &str| PreparedFor { device: device.to_owned(), ..asked() };
    let cases = [
        (
            named("Fictional GPU 9000 with the driver 620.1"),
            "it had been prepared for Fictional GPU 9000 with the driver 610.5, and this is Fictional GPU 9000 with the \
             driver 620.1",
        ),
        (
            named("Fictional GPU 9001 with the driver 610.5"),
            "it had been prepared for Fictional GPU 9000 with the driver 610.5, and this is Fictional GPU 9001 with the \
             driver 610.5",
        ),
        (
            PreparedFor { libraries: other, ..asked() },
            "it had been prepared by other versions of the libraries that run it",
        ),
        (PreparedFor { package: other, ..asked() }, "it had been prepared from other files of the model"),
        (PreparedFor { shapes: other, ..asked() }, "it had been prepared for other shapes"),
    ];
    for (now, why) in cases {
        assert_eq!(prepared.found(&now)?, PreparedFound::Amiss(why.to_owned()));
    }
    Ok(())
}

#[test]
fn a_change_of_any_library_that_runs_a_prepared_model_changes_their_hash() -> Tested {
    let prepared = Prepared::new()?;
    let needed = supplied(ModelRoute::Rtx).ok_or("no libraries")?.kinds();
    let names: BTreeSet<&str> = needed.iter().flatten().map(|needed| needed.library.name).collect();
    assert!(names.contains(RTX_PROVIDER_FILE) && names.len() > 3, "{names:?}");
    let (runtime, providers) = (Path::new("cpu/runtime"), Path::new("rtx"));
    let hash = || libraries_hash(&prepared.files, runtime, providers, prepared.deadline);
    let paths = std::iter::once(runtime.to_owned()).chain(names.iter().map(|name| providers.join(name)));
    let mut seen = vec![hash()?];
    for path in paths {
        for version in [b"first", b"later"] {
            clear(&prepared.files, &path)?;
            prepared.files.write(&path, version)?;
            let now = hash()?;
            assert!(!seen.contains(&now), "{}", path.display());
            seen.push(now);
        }
    }
    prepared.files.write(&providers.join("another.library"), b"of another route")?;
    assert_eq!(Some(&hash()?), seen.last());
    refuse_a_read(&prepared.files.faults, RTX_PROVIDER_FILE);
    let refused = hash().map_err(|failure| failure.to_string());
    let told = format!("{}: the fake files refused this read", providers.join(RTX_PROVIDER_FILE).display());
    assert_eq!(refused, Err(told));
    Ok(())
}

#[test]
fn a_file_that_is_gone_or_shorter_or_was_never_written_is_amiss_before_anything_is_opened() -> Tested {
    let longer = [long(), b"more".to_vec()].concat();
    let cases: [(&str, Option<&[u8]>, &str); 8] = [
        (ENGINE, Some(&longer), "its file step/first.engine was no longer as sift had written it"),
        (ENGINE, None, "its file step/first.engine was gone"),
        (ENGINE, Some(b"short"), "its file step/first.engine was no longer as sift had written it"),
        (CONTEXT, Some(b"b context"), "its file step/context.onnx was no longer as sift had written it"),
        ("step/other.engine", Some(b"foreign"), "a file step/other.engine lay there that sift had not written"),
        ("fold/context.onnx", Some(b"foreign"), "a file fold/context.onnx lay there that sift had not written"),
        (KERNELS, Some(b"kernel"), "its file step/first was no longer as sift had written it"),
        (KERNELS, None, "its file step/first was gone"),
    ];
    for (name, bytes, why) in cases {
        let prepared = Prepared::recorded()?;
        match bytes {
            Some(bytes) => prepared.altered(name, bytes)?,
            None => prepared.files.remove(&at(name))?,
        }
        assert_eq!(prepared.amiss()?.as_deref(), Some(why), "{name}");
    }
    Ok(())
}

#[test]
fn a_long_file_altered_in_its_middle_is_not_read_at_each_load_and_found_once_it_is_looked_for() -> Tested {
    let prepared = Prepared::recorded()?;
    let mut altered = long();
    altered.iter_mut().skip(1_000).take(1).for_each(|byte| *byte = 8);
    prepared.altered(ENGINE, &altered)?;
    let before = bytes_read(&prepared.files.faults);
    let PreparedFound::Whole(record) = prepared.found(&asked())? else { return Err("not whole".into()) };
    assert!(bytes_read(&prepared.files.faults).saturating_sub(before) < READ_AT_EACH_LOAD);
    let why = record.altered(&prepared.files, Path::new(PLACE), prepared.deadline)?;
    assert_eq!(why.as_deref(), Some("its file step/first.engine was no longer as sift had written it"));
    Ok(())
}

#[test]
fn a_record_that_cannot_be_used_is_amiss_and_one_that_cannot_be_read_is_an_error() -> Tested {
    let prepared = Prepared::recorded()?;
    let longest = usize::try_from(MOST_PREPARED_RECORD)?;
    let hash = ContentHash::of(b"libraries");
    let made_for = |device: &str, shapes: &str, files: &str| {
        let hashes = format!("\"libraries\":\"{hash}\",\"package\":\"{hash}\",\"shapes\":{shapes}");
        format!("{{\"files\":{{{files}}},\"made_for\":{{\"device\":{device},{hashes}}}}}").into_bytes()
    };
    let (shapes, unsized_file) = (format!("\"{hash}\""), format!("\"a\":{{\"bytes\":-1,\"hash\":\"{hash}\"}}"));
    let cases: [(Vec<u8>, &str); 8] = [
        (vec![b' '; longest.saturating_add(1)], "its record is larger than 65536 bytes"),
        (b"{}".to_vec(), "its record lacks `files`"),
        (b"{\"files\":[]}".to_vec(), "its record has `files` that are no JSON object"),
        (b"{\"files\":{}}".to_vec(), "its record lacks `made_for`"),
        (
            b"{\"files\":{},\"made_for\":\"amber\"}".to_vec(),
            "its record holds what it was made for as something other than a JSON object",
        ),
        (made_for("7", &shapes, ""), "its record has a `device` that is no text"),
        (made_for("\"card\"", "\"amber\"", ""), "its record has a `shapes` that is no hash"),
        (made_for("\"card\"", &shapes, &unsized_file), "its record has a `bytes` that is not a whole number"),
    ];
    for (bytes, why) in cases {
        prepared.altered(PREPARED_RECORD, &bytes)?;
        assert_eq!(prepared.amiss()?.as_deref(), Some(why));
    }
    refuse_a_read(&prepared.files.faults, PREPARED_RECORD);
    let refused = prepared.found(&asked()).map_err(|failure| failure.to_string());
    let told = format!("{}: the fake files refused this read", at(PREPARED_RECORD).display());
    assert_eq!(refused, Err(told));
    Ok(())
}

#[test]
fn a_record_that_leaves_out_the_hash_of_an_engine_is_not_believed() -> Tested {
    let prepared = Prepared::recorded()?;
    let hash = format!(",\"hash\":\"{}\"", ContentHash::of(&long()));
    let unhashed = prepared.record()?.written().replace(&hash, "");
    assert!(unhashed.len() < prepared.record()?.written().len());
    prepared.altered(PREPARED_RECORD, unhashed.as_bytes())?;
    assert_eq!(prepared.amiss()?.as_deref(), Some("its file step/first.engine was no longer as sift had written it"));
    Ok(())
}

#[test]
fn a_record_tells_before_a_load_what_preparing_is_left_for_a_device() -> Tested {
    let other = "Fictional GPU 9000 with the driver 611.0";
    let of = |made_for: &PreparedFor, prepared: &Prepared| {
        let PreparedFor { device, libraries, package, shapes } = made_for.clone();
        let load = LoadAsked { device: &device, libraries, package, shapes: Some(shapes) };
        preparing_left(&prepared.files, Path::new(PLACE), &load, prepared.deadline)
    };
    let left = |prepared: &Prepared, device: &str| of(&PreparedFor { device: device.to_owned(), ..asked() }, prepared);
    let (whole, unfinished) = (Prepared::recorded()?, Prepared::new()?);
    assert_eq!([left(&whole, &asked().device)?, left(&whole, other)?], [Some(Duration::ZERO), Some(TOOK)]);
    let hash = ContentHash::of(b"another");
    for another in [
        PreparedFor { libraries: hash, ..asked() },
        PreparedFor { package: hash, ..asked() },
        PreparedFor { shapes: hash, ..asked() },
    ] {
        assert_eq!(of(&another, &whole)?, Some(TOOK), "{another:?}");
    }
    assert_eq!(left(&unfinished, other)?, None);
    clear(&whole.files, &at(PREPARED_RECORD))?;
    whole.files.write(&at(PREPARED_RECORD), b"{}")?;
    assert_eq!(left(&whole, &asked().device)?, None);
    refuse_a_read(&whole.files.faults, PREPARED_RECORD);
    let refused = left(&whole, other).map_err(|failure| failure.to_string());
    assert_eq!(refused, Err(format!("{}: the fake files refused this read", at(PREPARED_RECORD).display())));
    Ok(())
}

#[test]
fn a_record_that_does_not_say_how_long_preparing_took_is_not_believed() -> Tested {
    let told = Prepared::recorded()?.record()?.written();
    assert_eq!(told.matches("42500").count(), 1, "{told}");
    let untold = told.replace("42500", "\"long\"");
    let refused = PreparedRecord::read(untold.as_bytes()).err();
    assert_eq!(refused.map(|flaw| format!("{flaw:?}").contains("took_ms")), Some(true));
    Ok(())
}

#[test]
fn a_record_reads_back_as_it_was_written() -> Tested {
    let record = Prepared::new()?.record()?;
    assert_eq!(PreparedRecord::read(record.written().as_bytes()), Ok(record));
    Ok(())
}

#[test]
fn hostile_records_are_never_believed_and_name_no_file_that_is_opened() -> Tested {
    let prepared = Prepared::recorded()?;
    let sound = prepared.record()?.written();
    prepared.files.write(Path::new("elsewhere.engine"), b"foreign")?;
    for seed in 0..SEEDS {
        let mut seeded = Seeded::new(seed);
        let mut bytes = sound.clone().into_bytes();
        let count = u64::try_from(bytes.len())?;
        for _ in 0..=seeded.below(4) {
            let place = usize::try_from(seeded.below(count))?;
            let drawn = seeded.bytes(1);
            bytes.iter_mut().skip(place).zip(drawn).for_each(|(byte, other)| *byte = other);
        }
        prepared.altered(PREPARED_RECORD, &bytes)?;
        if let PreparedFound::Whole(record) = prepared.found(&asked())? {
            let altered = record.altered(&prepared.files, Path::new(PLACE), prepared.deadline)?;
            let same = Ok(record) == PreparedRecord::read(sound.as_bytes());
            assert_eq!(altered.is_none(), same, "{seed}: {}", String::from_utf8_lossy(&bytes));
        }
    }
    let outside = sound.replace(ENGINE, "../../../../elsewhere.engine");
    prepared.altered(PREPARED_RECORD, outside.as_bytes())?;
    assert_eq!(prepared.amiss()?.as_deref(), Some("its file ../../../../elsewhere.engine was gone"));
    Ok(())
}
