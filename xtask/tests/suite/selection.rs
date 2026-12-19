use std::cell::RefCell;
use std::path::Path;

use xtask::proof::Selection;

use tempfile::tempdir;

use crate::proof::{adopted, mutating};
use crate::{Tested, put};

pub(crate) const SELECTED: &str = "(?:replace |in )(?:<impl .+? for )?(?:";

#[test]
fn a_function_is_selected_by_how_the_mutation_tool_names_it_and_never_by_a_bare_word() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let code = "pub struct Signal;\nimpl Signal {\n    pub fn nap(&self) {}\n}\nimpl Drop for Signal {\n    fn drop(&mut self) {}\n}\npub fn said() {}\n";
    adopted(root, code)?;
    put(root, "crates/one/src/lib.rs", &code.replace("{}", "{ let _ = 1; }"))?;
    let seen = RefCell::new(Vec::new());
    let caught = |_: &Path, selection: &Selection| {
        seen.borrow_mut().push(selection.pattern.clone());
        Some(0)
    };
    assert!(mutating(root, &caught).green);
    let method = r"Signal(?:<[^>]*>)?>?::";
    let expected = format!(r"{SELECTED}{method}drop|{method}nap|said)\b");
    assert_eq!(seen.borrow().clone(), [expected]);
    Ok(())
}
