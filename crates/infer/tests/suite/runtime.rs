use sift_infer::session::Runtime;
use sift_testkit::runtime::{library, shared};

use crate::Tested;

#[test]
fn a_second_runtime_in_one_process_is_refused_by_the_library() -> Tested {
    let Some(path) = library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    let _first = shared()?;
    let second = Runtime::open(&path).err().map(|breakdown| breakdown.to_string());
    assert_eq!(second.as_deref(), Some("the runtime failed: only one environment is allowed per process"));
    Ok(())
}
