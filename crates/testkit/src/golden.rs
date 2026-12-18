use std::fs;
use std::path::Path;

pub fn assert_golden(crate_folder: &Path, name: &str, actual: &str) {
    let golden = crate_folder.join("tests").join("golden").join(name);
    let held = fs::read_to_string(&golden).unwrap_or_default();
    if held != actual {
        let fresh = golden.with_file_name(format!("{name}.new"));
        let written =
            fs::create_dir_all(crate_folder.join("tests").join("golden")).and_then(|()| fs::write(&fresh, actual));
        assert_eq!(written.map_err(|error| error.to_string()), Ok(()));
    }
    assert_eq!(
        held, actual,
        "tests/golden/{name} differs: the new text is in tests/golden/{name}.new for the reviewer"
    );
}
