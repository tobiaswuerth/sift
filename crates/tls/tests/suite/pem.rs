use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_store::files::Files;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::memory::Memory;
use sift_tls::pem::pem;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST: usize = 1 << 20;
const READABLE: &str = "give a PEM file that sift may read";

fn read(clock: &Arc<dyn Clock>, held: &[u8], name: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let files = Memory::from(Arc::clone(clock));
    files.write(Path::new("door.pem"), held)?;
    Ok(pem(&files, clock.as_ref(), Path::new(name))?)
}

fn refused(clock: &Arc<dyn Clock>, held: &[u8], name: &str) -> Result<String, Box<dyn std::error::Error>> {
    Ok(read(clock, held, name).err().ok_or("the file was read")?.to_string())
}

fn still() -> Arc<dyn Clock> {
    Arc::new(Still::default())
}

#[test]
fn a_file_is_read_whole_up_to_a_mebibyte_and_one_byte_more_is_refused() -> Tested {
    let most: Vec<u8> = b"sift".repeat(MOST / 4);
    assert_eq!(read(&still(), &most, "door.pem")?, most);
    assert_eq!(read(&still(), b"", "door.pem")?, b"");
    let more = refused(&still(), &[most, b"!".to_vec()].concat(), "door.pem")?;
    assert_eq!(more, format!("door.pem holds more than 1 MiB: {READABLE}"));
    Ok(())
}

#[test]
fn a_file_that_is_not_there_or_not_read_within_five_seconds_is_named() -> Tested {
    let gone = refused(&still(), b"held", "gone.pem")?;
    assert_eq!(gone, format!("gone.pem is missing: {READABLE}"));
    let slow = |seconds| -> Arc<dyn Clock> {
        let ticking = Ticking::default();
        ticking.tick(Duration::from_secs(seconds));
        Arc::new(ticking)
    };
    assert_eq!(read(&slow(4), b"held", "door.pem")?, b"held");
    let late = refused(&slow(5), b"held", "door.pem")?;
    assert_eq!(late, format!("reading door.pem passed its deadline: {READABLE}"));
    Ok(())
}
