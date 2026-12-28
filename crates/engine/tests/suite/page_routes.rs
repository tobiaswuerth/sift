use std::error::Error;
use std::fs;
use std::path::Path;

use sift_engine::call::Wait;
use sift_engine::reply::{ModelStatus, PagesReading, PagesWaiting};

use crate::rig::{Tested, status};
use crate::scans::{Scans, only};

#[test]
fn the_engine_goes_by_the_names_of_the_packages_and_leaves_their_contents_to_the_worker() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let folder = scans.rig.home.read()?.reader.package().cloned().ok_or("the reader's folder")?;
    for held in fs::read_dir(folder)? {
        fs::write(held?.path().join("cpu").join("weights.safetensors"), "other weights")?;
    }
    let synced = only(&scans.engine()?, "scans", Wait::Pages)?;
    assert_eq!((synced.pages, synced.fault), (PagesWaiting::default(), None));
    Ok(())
}

fn lone_reader(folder: &Path) -> Result<(), Box<dyn Error>> {
    for held in fs::read_dir(folder)? {
        let path = held?.path();
        if fs::read_to_string(path.join("package.json"))?.contains("\"layout\"") {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

#[test]
fn a_reading_model_that_lost_a_part_since_it_was_set_leaves_the_pages_waiting_and_names_the_part() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let folder = scans.rig.home.read()?.reader.package().cloned().ok_or("the reader's folder")?;
    lone_reader(&folder)?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    let PagesReading::Ended(why) = synced.pages.reading else { return Err("a reading that ended".into()) };
    let lacking = format!("`{}` holds no whole reading model, as it lacks a layout", folder.display());
    assert!(why.contains(&lacking), "{why}");
    assert_eq!((synced.pages.pages, synced.fault), (1, Some(format!("pages: {why}"))));
    let ModelStatus::Failed(told) = status(&engine)?.reader else { return Err("a reader that failed".into()) };
    assert!(told.contains(&lacking), "{told}");
    Ok(())
}
