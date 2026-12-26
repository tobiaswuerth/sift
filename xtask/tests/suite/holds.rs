use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::holds::{shared, whole};

use crate::Tested;

fn taken(path: &Path) -> io::Result<bool> {
    Ok(whole(path)?.is_some())
}

#[test]
fn a_whole_hold_keeps_every_other_out_and_a_shared_one_only_a_whole_one_until_the_last_is_dropped() -> Tested {
    let folder = tempdir()?;
    let path = folder.path().join("held");
    let first = whole(&path)?;
    assert_eq!((first.is_some(), taken(&path)?, shared(&path).is_ok()), (true, false, false));
    drop(first);
    let (one, other) = (shared(&path)?, shared(&path)?);
    assert!(!taken(&path)?);
    drop(one);
    assert!(!taken(&path)?);
    drop(other);
    assert!(taken(&path)?);
    assert_eq!(fs::read(&path)?, b"");
    let missing = folder.path().join("no such folder/held");
    assert_eq!(whole(&missing).map(|held| held.is_some()).map_err(|error| error.kind()), Err(io::ErrorKind::NotFound));
    assert_eq!(shared(&missing).map(drop).map_err(|error| error.kind()), Err(io::ErrorKind::NotFound));
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_hold_on_windows_refuses_a_program_that_opens_the_file_as_one_inside_wsl_does() -> Tested {
    let folder = tempdir()?;
    let path = folder.path().join("held");
    let in_use = Some(32);
    let opened = |write: bool| fs::File::options().read(true).write(write).open(&path).map(drop);
    let refused = |write: bool| opened(write).map_err(|error| error.raw_os_error());
    let held = whole(&path)?;
    assert_eq!((refused(false), refused(true)), (Err(in_use), Err(in_use)));
    drop(held);
    let lent = shared(&path)?;
    assert_eq!((refused(false), refused(true)), (Ok(()), Err(in_use)));
    drop(lent);
    let inside = fs::File::open(&path)?;
    assert!(!taken(&path)?);
    drop(inside);
    assert!(taken(&path)?);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_file_that_a_program_of_windows_holds_and_so_cannot_be_opened_counts_as_held() -> Tested {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempdir()?;
    let path = folder.path().join("held");
    fs::write(&path, "")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444))?;
    assert!(!taken(&path)?);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    assert!(taken(&path)?);
    Ok(())
}
