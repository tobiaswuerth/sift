#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::{Path, PathBuf};

#[cfg(unix)]
use serde_json::{Value, json};

#[cfg(unix)]
use crate::meaning::modelled;
#[cfg(unix)]
use crate::rig::{Tested, at, binary, command_of, json, quiet, set_package, sift, worker};

#[cfg(unix)]
const CUT_AFTER: usize = 24;
#[cfg(unix)]
const WHOLE_FIRST: &str = "hello load";

#[cfg(unix)]
fn assert_whole(synced: &Value) {
    let passages = at(synced, "/synced/0/passages");
    assert!(passages.as_u64().is_some_and(|count| count >= 2), "{synced}");
    let told = ["state", "fault", "restarts", "encoded"].map(|name| at(synced, &format!("/synced/0/{name}")));
    assert_eq!(told, [json!("done"), json!(null), json!(1), passages]);
}

#[cfg(unix)]
fn cut_off_once(folder: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let (program, model) = (folder.join("sift"), folder.join("sift-model"));
    fs::create_dir(folder)?;
    fs::copy(binary(), &program)?;
    let (once, anew, worker) = (folder.join("once"), folder.join("anew"), worker()?);
    let (first, again, real) = (once.display(), anew.display(), worker.display());
    let script = format!(
        r#"#!/bin/sh
if mkdir '{first}'; then
    {{
        for whole in {WHOLE_FIRST}; do
            head=$(dd bs=1 count=16 2>/dev/null | od -An -v -to1)
            read low middle high rest <<HEAD
$head
HEAD
            printf "$(printf '\\%s' $head)"
            dd bs=1 count=$((0$low + 0$middle * 256 + 0$high * 65536)) 2>/dev/null
        done
        dd bs=1 count={CUT_AFTER} 2>/dev/null
    }} | '{real}' "$@"
    exit
fi
mkdir '{again}'
exec '{real}' "$@"
"#
    );
    fs::write(&model, script)?;
    fs::set_permissions(&model, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(program)
}

#[cfg(unix)]
#[test]
fn a_sync_outlives_the_end_of_the_engines_own_model_worker_in_the_middle_of_its_first_batch() -> Tested {
    let (kit, model) = modelled()?;
    let folder = kit.root.join("programs");
    let program = cut_off_once(&folder)?;
    set_package(&kit.home, "model", &model)?;
    assert_whole(&json(&command_of(&program, Some(&kit.home), &["sync"]).output()?)?);
    assert!(folder.join("once").is_dir() && folder.join("anew").is_dir());
    quiet(&kit.home)?;
    Ok(())
}
