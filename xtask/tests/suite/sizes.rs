use xtask::sizes;

use crate::source;

#[test]
fn a_module_of_400_lines_fits_and_one_of_401_is_named() {
    assert_eq!(sizes::MOST_LINES, 400);
    let sources = [
        source("crates/one/src/long.rs", &"line\n".repeat(401)),
        source("crates/one/src/fits.rs", &"line\n".repeat(400)),
        source("crates/one/src/empty.rs", ""),
    ];
    assert_eq!(sizes::faults(&sources), ["crates/one/src/long.rs has 401 lines, the most is 400: split the module"]);
    assert_eq!(sizes::faults(&[]), Vec::<String>::new());
}
