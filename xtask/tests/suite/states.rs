use std::fs;

use tempfile::tempdir;
use xtask::states::{FileState, Ground, Look, States, parsed, taken, written};

use crate::{Tested, dated, put};

const HASH: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn a_look_comes_back_from_its_text_as_it_was_and_a_text_cut_short_does_not() {
    let state = |size: u64| FileState { size, changed: 7, hash: HASH.to_owned() };
    let states: States = [("a b.rs".to_owned(), state(1)), ("line\nbreak".to_owned(), state(2))].into();
    let look: Look = [("top/one".to_owned(), states), ("top/two".to_owned(), States::new())].into();
    assert_eq!(parsed(&written(&look)), Some(look));
    assert_eq!(parsed(""), Some(Look::new()));
    let ground = "=top\0";
    for cut in [
        format!("{HASH} 1 7 a.rs\0"),
        format!("{ground}{HASH} 1 7\0"),
        format!("{ground}{HASH} 1\0"),
        format!("{ground}{HASH}\0"),
        format!("{ground}{HASH} x 7 a.rs\0"),
        format!("{ground}{HASH} 1 x a.rs\0"),
        format!("{ground}0123 1 7 a.rs\0"),
    ] {
        assert_eq!(parsed(&cut), None, "{cut:?}");
    }
}

#[test]
fn a_file_is_read_again_only_when_its_size_or_its_time_changed() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "xtask/a.rs", "one")?;
    put(root, "xtask/b.rs", "two")?;
    let grounds = || [Ground { top: root.to_path_buf(), watched: vec!["xtask".to_owned(), "gone".to_owned()] }];
    let first = taken(&grounds(), &Look::new())?;
    assert_eq!(first.read, 2);
    let again = taken(&grounds(), &first.look)?;
    assert_eq!((again.read, &again.look), (0, &first.look));
    fs::write(root.join("xtask/a.rs"), "three")?;
    assert_eq!(taken(&grounds(), &again.look)?.read, 1);
    dated(&root.join("xtask/b.rs"), std::time::Duration::from_hours(1))?;
    let last = taken(&grounds(), &again.look)?;
    assert_eq!(last.read, 2);
    Ok(())
}
