use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::container::{Container, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, bytes_read};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_footer_said_to_be_larger_than_any_file_of_its_length_has_is_damage_and_is_not_read() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
    let files = Memory::from(clock);
    let path = Path::new("large");
    let mut bytes = packed(&[Tagged { tag: "a", bytes: &vec![7; 8 << 20] }]).bytes;
    let size = bytes.len().checked_sub(22).ok_or("a tail")?;
    *bytes.get_mut(size).ok_or("the footer's size")? = 0x70;
    files.write(path, &bytes)?;
    let cache = Cache::new(0);
    let opened = Container::open(Io { files: &files, cache: &cache, deadline }, path);
    assert_eq!(opened.err(), Some(Failure::Damaged(path.to_owned())));
    assert_eq!(bytes_read(&files.faults), 8 + 24);
    Ok(())
}
