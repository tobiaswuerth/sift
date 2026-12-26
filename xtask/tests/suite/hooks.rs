use std::fs;

use xtask::steps::{STEPS, Step};

use crate::{Tested, real_root};

const HOOKS: [&str; 4] = ["commit-msg", "pre-commit", "pre-merge-commit", "pre-push"];

#[test]
fn the_hooks_run_the_bar_before_a_commit_and_a_merge_read_the_message_and_read_again_what_a_push_sends() -> Tested {
    let folder = real_root().join("hooks");
    let entries: Vec<fs::DirEntry> = fs::read_dir(&folder)?.collect::<Result<_, _>>()?;
    let mut held: Vec<String> = entries.iter().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    held.sort();
    assert_eq!(held, HOOKS);
    assert_eq!(xtask::layout::unkept(&HOOKS.map(|name| format!("hooks/{name}"))), Vec::<String>::new());
    let runs = |name: &str| fs::read_to_string(folder.join(name)).map(|text| text.replace('\r', ""));
    assert_eq!(runs("commit-msg")?, "#!/bin/sh\nexec cargo xtask message \"$1\"\n");
    assert_eq!(runs("pre-commit")?, "#!/bin/sh\nexec cargo xtask bar\n");
    assert_eq!(runs("pre-merge-commit")?, "#!/bin/sh\nexec cargo xtask bar\n");
    assert_eq!(runs("pre-push")?, "#!/bin/sh\nexec cargo xtask gate private history\n");
    let light = |step: &&Step| ["private", "history"].contains(&step.name) && !step.check.alone();
    assert_eq!(STEPS.iter().filter(light).count(), 2);
    Ok(())
}

#[test]
fn every_hook_is_stored_executable_since_git_on_linux_passes_over_one_that_is_not() -> Tested {
    let stored = xtask::files::git(real_root(), &["ls-files", "--stage", "hooks"])?;
    let modes: Vec<String> = stored
        .lines()
        .filter_map(|line| Some(format!("{} {}", line.split(' ').next()?, line.rsplit('/').next()?)))
        .collect();
    assert_eq!(modes, HOOKS.map(|name| format!("100755 {name}")));
    Ok(())
}
