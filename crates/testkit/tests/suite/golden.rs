use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};

use sift_testkit::golden::assert_golden;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_golden_that_differs_leaves_the_new_text_beside_it_and_a_match_passes() -> Tested {
    let folder = tempfile::tempdir()?;
    let golden = folder.path().join("tests/golden/said.txt");
    let fresh = golden.with_file_name("said.txt.new");
    let outcome = match catch_unwind(AssertUnwindSafe(|| assert_golden(folder.path(), "said.txt", "fresh\n"))) {
        Ok(()) => "passed",
        Err(_) => "failed",
    };
    assert_eq!(outcome, "failed");
    assert_eq!(fs::read_to_string(&fresh)?, "fresh\n");
    assert!(!golden.exists());
    fs::remove_file(&fresh)?;
    fs::write(&golden, "fresh\n")?;
    assert_golden(folder.path(), "said.txt", "fresh\n");
    assert_eq!(fs::read_to_string(&golden)?, "fresh\n");
    assert!(!fresh.exists());
    Ok(())
}

#[test]
fn a_new_golden_file_that_cannot_be_written_fails() -> Tested {
    let folder = tempfile::tempdir()?;
    fs::create_dir_all(folder.path().join("tests"))?;
    let blocked = folder.path().join("tests").join("golden");
    fs::write(&blocked, "not a folder")?;
    let outcome = match catch_unwind(AssertUnwindSafe(|| assert_golden(folder.path(), "said.txt", "fresh\n"))) {
        Ok(()) => "passed",
        Err(_) => "failed",
    };
    assert_eq!(outcome, "failed");
    assert_eq!(fs::read_to_string(&blocked)?, "not a folder");
    Ok(())
}
