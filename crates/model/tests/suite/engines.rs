use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::time::Clock;
use sift_model::engines::{gpu_folder, has_engine};
use sift_model::trial::untried;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_gpu_gives_its_folder_the_letters_and_digits_of_its_name() {
    let cases = [
        ("NVIDIA GeForce RTX 4090", "nvidia-geforce-rtx-4090"),
        ("---((NVIDIA))!!  GeForce---RTX   4090  ---", "nvidia-geforce-rtx-4090"),
        ("((---))", "gpu"),
        ("", "gpu"),
    ];
    for (device, folder) in cases {
        assert_eq!(gpu_folder(device), folder, "{device}");
    }
}

#[test]
fn a_package_has_an_engine_only_where_one_for_this_very_gpu_is_whole() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (files, package) = (Memory::from(clock), Path::new("package"));
    let device = "NVIDIA GeForce RTX 4090";
    let there = || has_engine(&files, package, device);
    assert!(!there()?);
    for other in [
        "nvidia-geforce-rtx-4090-ti-10.16.1/8x4096/engine.json",
        "nvidia-geforce-rtx-409-10.16.1/8x4096/engine.json",
        "nvidia-geforce-rtx-4090-/8x4096/engine.json",
        "nvidia-geforce-rtx-4090/8x4096/engine.json",
        "nvidia-geforce-rtx-4090-24-10.16.1/8x4096/engine.json",
        "nvidia-geforce-rtx-4090-10.16.1/8x4096/engine.plan",
        ".building/0/engine.json",
    ] {
        files.write(&package.join("engines").join(other), b"{}")?;
        assert!(!there()?, "{other}");
    }
    files.write(&package.join("engines/nvidia-geforce-rtx-4090-10.16.1/32x4096/engine.json"), b"{}")?;
    assert!(there()?);
    Ok(())
}

#[test]
fn the_sets_of_engines_that_nobody_measured_are_those_with_a_record_and_no_note() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (files, package) = (Memory::from(clock), Path::new("package"));
    let device = "NVIDIA GeForce RTX 4090";
    let built = package.join("engines").join("nvidia-geforce-rtx-4090-10.16.1");
    assert_eq!(untried(&files, package, device)?, Vec::<PathBuf>::new());
    for held in ["8x4096/engine.json", "16x4096/engine.json", "16x4096/trial.json", "32x4096/trial.json"] {
        files.write(&built.join(held), b"{}")?;
    }
    files.write(&package.join("engines/nvidia-geforce-rtx-3060-10.16.1/4x4096/engine.json"), b"{}")?;
    assert_eq!(untried(&files, package, device)?, [built.join("8x4096")]);
    files.write(&built.join("8x4096").join("trial.json"), b"{}")?;
    assert_eq!(untried(&files, package, device)?, Vec::<PathBuf>::new());
    Ok(())
}
