use std::fs;

use tempfile::tempdir;
use xtask::guard::Answer;
use xtask::notes::lapse;
use xtask::seal::hashed;
use xtask::states::{FileState, Ground, LARGEST_READ, Look, States, TOO_LARGE, changes, parsed, taken, written};

use crate::guard_after::Repository;
use crate::{Still, Tested, dated, put};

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

#[test]
fn a_file_beyond_the_largest_that_is_read_is_judged_by_its_size_and_its_time() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let hour = std::time::Duration::from_hours(1);
    let sized = |name: &str, size: u64| -> std::io::Result<()> {
        put(root, name, "")?;
        fs::File::options().write(true).open(root.join(name))?.set_len(size)?;
        dated(&root.join(name), hour)
    };
    let look = || taken(&[Ground { top: root.to_path_buf(), watched: vec!["proof".to_owned()] }], &Look::new());
    let hash = |seen: &Look, name: &str| {
        seen.values().find_map(|states| states.get(name)).map_or_default(|state| state.hash.clone())
    };
    sized("proof/most", LARGEST_READ)?;
    sized("proof/over", LARGEST_READ.saturating_add(1))?;
    let first = look()?.look;
    assert_eq!(hash(&first, "proof/most"), hashed(&fs::read(root.join("proof/most"))?));
    let over = hash(&first, "proof/over");
    assert_eq!((over.starts_with(TOO_LARGE), hash(&first, "proof/most").starts_with(TOO_LARGE)), (true, false));
    assert_eq!(parsed(&written(&first)).as_ref(), Some(&first));
    fs::remove_file(root.join("proof/most"))?;
    let before = look()?.look;
    assert_eq!(changes(&before, &look()?.look), []);
    dated(&root.join("proof/over"), hour.saturating_mul(2))?;
    let later = look()?.look;
    sized("proof/over", LARGEST_READ.saturating_add(2))?;
    let larger = look()?.look;
    for (then, now) in [(&before, &later), (&before, &larger)] {
        let told: Vec<String> = changes(then, now).into_iter().map(|change| change.path).collect();
        assert_eq!(told, ["proof/over"]);
    }
    Ok(())
}

#[test]
fn a_file_of_another_size_is_read_again_though_its_time_is_the_same() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let hour = std::time::Duration::from_hours(1);
    let grounds = || [Ground { top: root.to_path_buf(), watched: vec!["xtask".to_owned()] }];
    put(root, "xtask/a.rs", "one")?;
    dated(&root.join("xtask/a.rs"), hour)?;
    let first = taken(&grounds(), &Look::new())?;
    fs::write(root.join("xtask/a.rs"), "three")?;
    dated(&root.join("xtask/a.rs"), hour)?;
    assert_eq!(taken(&grounds(), &first.look)?.read, 1);
    Ok(())
}

#[test]
fn a_look_that_read_nothing_new_leaves_the_record_of_hashes_alone() -> Tested {
    let own = Repository::new()?;
    let hour = std::time::Duration::from_hours(1);
    let hashes = own.path(".git/sift-guard/hashes");
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    dated(&hashes, hour)?;
    assert_eq!(own.begun("b", "2"), Answer::Passed);
    assert_eq!(fs::metadata(&hashes)?.modified()?, std::time::UNIX_EPOCH + hour);
    Ok(())
}

#[test]
fn a_note_lapses_only_once_it_is_older_than_it_is_kept() -> Tested {
    let folder = tempdir()?;
    let note = folder.path().join("note");
    let kept = std::time::Duration::from_secs(60);
    for (age, stays) in [(kept, true), (kept + std::time::Duration::from_secs(1), false)] {
        put(folder.path(), "note", "")?;
        dated(&note, crate::START.saturating_sub(age))?;
        let entry = fs::read_dir(folder.path())?.next().ok_or("no entry")??;
        lapse(&entry, kept, &Still)?;
        assert_eq!(note.exists(), stays, "{age:?}");
    }
    Ok(())
}
