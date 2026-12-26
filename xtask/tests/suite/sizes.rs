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

#[test]
fn a_line_counts_once_for_each_120_letters() {
    let wide = |letters: usize| "\u{e9}".repeat(letters);
    let told = |first: &str| {
        let text = format!("{first}\n{}", "line\n".repeat(398));
        sizes::faults(&[source("crates/one/src/a.rs", &text)])
    };
    assert_eq!(told(&wide(120)), Vec::<String>::new());
    assert_eq!(told(&wide(240)), Vec::<String>::new());
    let said = "has 401 lines, a line counting once for each 120 letters, the most is 400: split the module";
    assert_eq!(told(&wide(241)), [format!("crates/one/src/a.rs {said}")]);
}
