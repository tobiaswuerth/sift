use std::fs;
use std::path::{Path, PathBuf};

use sift_cli::graphics::{Prober, probed, probers};
use sift_store::clock::SystemClock;

use crate::rig::Tested;
use crate::wheels::gpu;

fn standing_in(folder: &Path, name: &str, says: &str, code: u8) -> Result<PathBuf, std::io::Error> {
    let (name, script) = if cfg!(windows) {
        (format!("{name}.cmd"), format!("@echo {says}\r\n@exit /b {code}\r\n"))
    } else {
        (name.to_owned(), format!("#!/bin/sh\necho '{says}'\nexit {code}\n"))
    };
    let place = folder.join(name);
    fs::write(&place, script)?;
    allow(&place)?;
    Ok(place)
}

#[cfg(unix)]
fn allow(place: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(place, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn allow(place: &Path) -> std::io::Result<()> {
    fs::metadata(place).map(drop)
}

#[test]
fn the_first_program_that_lists_a_gpu_is_believed_and_else_the_first_that_is_there_is_named_with_what_it_said() -> Tested
{
    let folder = tempfile::tempdir()?;
    let line = "Harbour RTX, 591.44, 24000, 8.9";
    let good = standing_in(folder.path(), "good", line, 0)?;
    let failing = standing_in(folder.path(), "failing", line, 9)?;
    let mute = standing_in(folder.path(), "mute", "No devices were found", 0)?;
    let gone = folder.path().join("gone");
    let clock = SystemClock::default();
    let asked = |programs: &[&PathBuf]| {
        let probers = programs.iter().map(|program| Prober { program: PathBuf::from(program), hosted: false });
        probed(&probers.collect::<Vec<_>>(), &clock).map_err(|fault| fault.to_string())
    };
    let mut wanted = gpu(0, "sm89");
    wanted.memory = 24_000 << 20;
    assert_eq!(asked(&[&gone, &good, &mute]), Ok(wanted));
    let silent = Err(format!("no NVIDIA GPU answers here: {} lists none", mute.display()));
    assert_eq!([asked(&[&mute]), asked(&[&mute, &failing]), asked(&[&gone, &mute])], [0; 3].map(|_| silent.clone()));
    let failed = format!("no NVIDIA GPU answers here: {} ended with a failure: {line}", failing.display());
    assert_eq!(asked(&[&failing, &gone]), Err(failed));
    let missing = asked(&[&gone]).err().unwrap_or_default();
    assert!(missing.starts_with(&format!("no NVIDIA GPU answers here: {}: ", gone.display())), "{missing}");
    let nobody = "no NVIDIA GPU answers here: this system has no program to ask for one".to_owned();
    assert_eq!(asked(&[]), Err(nobody));
    Ok(())
}

#[test]
fn a_gpu_is_asked_for_by_the_program_in_the_systems_own_folder_and_a_hosted_linux_asks_its_hosts_first() {
    let asked: Vec<(PathBuf, bool)> = probers().into_iter().map(|prober| (prober.program, prober.hosted)).collect();
    if cfg!(windows) {
        let own =
            |(program, _): &(PathBuf, bool)| program.is_absolute() && program.ends_with("System32/nvidia-smi.exe");
        assert_eq!(asked.iter().map(|each| (own(each), each.1)).collect::<Vec<_>>(), [(true, false)], "{asked:?}");
    } else {
        let hosted = (PathBuf::from("/usr/lib/wsl/lib/nvidia-smi"), true);
        assert_eq!(asked, [hosted, (PathBuf::from("/usr/bin/nvidia-smi"), false)]);
    }
}
