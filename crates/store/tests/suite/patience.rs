use std::cell::Cell;
use std::io;
use std::path::Path;
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_store::failure::Failure;
use sift_store::patience::{LONGEST_DENIAL, insisted};
use sift_testkit::clock::Still;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn denied(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied
}

fn passed(clock: &Still) -> Duration {
    clock.now().since(Moment::default())
}

#[test]
fn what_is_denied_once_is_done_on_the_second_try() -> Tested {
    let (clock, tries) = (Still::default(), Cell::new(0));
    let done = insisted(&clock, Path::new("stage"), denied, || {
        tries.set(tries.get() + 1);
        if tries.get() == 1 { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok("moved") }
    })??;
    assert_eq!((done, tries.get(), passed(&clock)), ("moved", 2, Duration::from_millis(1)));
    Ok(())
}

#[test]
fn what_stays_denied_is_given_up_after_two_seconds_and_says_how_often_it_was_tried() {
    let (clock, tries) = (Still::default(), Cell::new(0));
    let done = insisted(&clock, Path::new("stage"), denied, || -> io::Result<()> {
        tries.set(tries.get() + 1);
        Err(io::ErrorKind::PermissionDenied.into())
    });
    let failure = done.err();
    assert_eq!(failure, Some(Failure::Barred { path: "stage".into(), tries: 12 }));
    assert_eq!((tries.get(), passed(&clock), LONGEST_DENIAL), (12, LONGEST_DENIAL, Duration::from_secs(2)));
    assert_eq!(
        failure.map_or_default(|failure| failure.to_string()),
        "stage cannot be moved or removed: 12 tries were denied, as while another program holds it open; close that \
         program or give permission, then try again"
    );
}

#[test]
fn any_other_error_is_passed_on_at_once() -> Tested {
    let (clock, tries) = (Still::default(), Cell::new(0));
    let done = insisted(&clock, Path::new("stage"), denied, || -> io::Result<()> {
        tries.set(tries.get() + 1);
        Err(io::ErrorKind::NotFound.into())
    })?;
    assert_eq!(done.map_err(|error| error.kind()), Err(io::ErrorKind::NotFound));
    assert_eq!((tries.get(), passed(&clock)), (1, Duration::ZERO));
    Ok(())
}
