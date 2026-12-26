use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::Value;

use crate::credits::credit_file;
use crate::files::{RUST_FILE, git_folder, replace, walked};
use crate::guard_folder::GUARD_FOLDER;
use crate::seal::hashed;

pub const GUARD_PROGRAM: &str = if cfg!(windows) { "xtask.exe" } else { "xtask" };
const GUARD_WRITING: &str = "xtask.writing";
pub const PLACED_RECORD: &str = if cfg!(windows) { "xtask.exe.placed" } else { "xtask.placed" };
const GUARD_SOURCES: &str = "xtask/src";
const AGENT_FOLDER: &str = ".claude";
const AGENT_SETTINGS: &str = ".claude/settings.local.json";
const EVERY_TOOL: &[&str] = &["*", ""];
const EVENTS: &[&str] = &["PreToolUse", "PostToolUse", "PostToolUseFailure"];
pub const HOOK_SECONDS: u64 = 10;
const RUN_BY_COMMAND: &str = "command";
const HOOKS_OFF: &str = "disableAllHooks";
pub const UNCALLED: &str = "does not call the guard before and after every tool, or lets a call through when the guard fails, so \
                            sub-agents are held to nothing: give it a hook of `PreToolUse`, one of `PostToolUse` and one \
                            of `PostToolUseFailure`, each with the matcher `*`, the argument `guard`, \
                            `\"type\": \"command\"`, `\"timeout\": 10` or more, `\"onFailure\": \"block\"`, no \
                            `disableAllHooks`, and the command";
pub const OUTDATED: &str = "changed after this gate tool was built, so the tool would judge by rules that no longer \
                         stand: start it through `cargo xtask`, which builds it anew; where that changes nothing, the \
                         time of the file lies ahead of the clock";

pub enum Placed {
    Here(PathBuf),
    Elsewhere(PathBuf),
}

struct Post {
    checkout: PathBuf,
    folder: PathBuf,
}

impl Post {
    fn of(root: &Path) -> io::Result<Self> {
        let git = git_folder(root)?;
        Ok(Self { checkout: git.parent().unwrap_or(&git).to_path_buf(), folder: git.join(GUARD_FOLDER) })
    }

    fn program(&self) -> PathBuf {
        self.folder.join(GUARD_PROGRAM)
    }

    fn record(&self) -> io::Result<String> {
        Ok(format!("{}\n{}\n", hashed(&fs::read(self.program())?), sources(&self.checkout)?))
    }
}

fn sources(root: &Path) -> io::Result<String> {
    let mut listed = String::new();
    if root.join(GUARD_SOURCES).is_dir() {
        for path in walked(root, GUARD_SOURCES)? {
            listed.push_str(&hashed(&fs::read(root.join(&path))?));
            listed.extend([" ", path.as_str(), "\n"]);
        }
    }
    Ok(hashed(listed.as_bytes()))
}

fn unlike(program: &Path, placed: &Path) -> io::Result<bool> {
    match fs::File::options().append(true).open(placed) {
        Ok(_unused) => Ok(fs::read(program)? != fs::read(placed)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn lay(post: &Post, program: &Path) -> io::Result<()> {
    let writing = post.folder.join(GUARD_WRITING);
    fs::copy(program, &writing)?;
    fs::File::options().append(true).open(&writing)?.sync_all()?;
    fs::rename(&writing, post.program())
}

pub fn newer(root: &Path, program: &Path) -> io::Result<Option<String>> {
    if !root.join(GUARD_SOURCES).is_dir() {
        return Ok(None);
    }
    let built = fs::metadata(program)?.modified()?;
    for path in walked(root, GUARD_SOURCES)?.into_iter().filter(|path| path.ends_with(RUST_FILE)) {
        if fs::metadata(root.join(&path))?.modified()? > built {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

pub fn place(root: &Path, program: &Path) -> io::Result<Placed> {
    let post = Post::of(root)?;
    if fs::canonicalize(root)? != fs::canonicalize(&post.checkout)? {
        return Ok(Placed::Elsewhere(post.checkout));
    }
    if let Some(source) = newer(root, program)? {
        return Err(io::Error::other(format!("{source} {OUTDATED}")));
    }
    fs::create_dir_all(&post.folder)?;
    let differs = unlike(program, &post.program())?;
    credit_file(root, &post.program(), &fs::read(program)?)?;
    if differs {
        lay(&post, program)?;
    }
    let (file, record) = (post.folder.join(PLACED_RECORD), post.record()?);
    credit_file(root, &file, record.as_bytes())?;
    replace(&file, record.as_bytes())?;
    Ok(Placed::Here(post.program()))
}

fn calls_the_guard(hook: &Value, program: &str) -> bool {
    let command = hook.get("command").and_then(Value::as_str).unwrap_or_default().replace('\\', "/");
    let guards = hook.get("args").and_then(Value::as_array).is_some_and(|words| words.as_slice() == ["guard"]);
    let blocks = hook.get("onFailure").and_then(Value::as_str) == Some("block");
    let runs = hook.get("type").and_then(Value::as_str) == Some(RUN_BY_COMMAND);
    let waits = hook.get("timeout").and_then(Value::as_u64).is_some_and(|seconds| seconds >= HOOK_SECONDS);
    command.eq_ignore_ascii_case(program) && guards && blocks && runs && waits
}

fn guards_all(group: &Value, program: &str) -> bool {
    let matcher = group.get("matcher").and_then(Value::as_str).unwrap_or_default();
    let hooks = group.get("hooks").and_then(Value::as_array).cloned().unwrap_or_default();
    EVERY_TOOL.contains(&matcher) && hooks.iter().any(|hook| calls_the_guard(hook, program))
}

fn hooked(settings: &str, program: &str) -> bool {
    let read: Value = serde_json::from_str(settings).unwrap_or_default();
    if read.get(HOOKS_OFF).and_then(Value::as_bool) == Some(true) {
        return false;
    }
    EVENTS.iter().all(|event| {
        let groups = read.pointer(&format!("/hooks/{event}")).and_then(Value::as_array).cloned().unwrap_or_default();
        groups.iter().any(|group| guards_all(group, program))
    })
}

fn unhooked(post: &Post) -> Vec<String> {
    if !post.checkout.join(AGENT_FOLDER).is_dir() {
        return Vec::new();
    }
    let program = post.program().to_string_lossy().replace('\\', "/");
    let settings = fs::read_to_string(post.checkout.join(AGENT_SETTINGS)).unwrap_or_default();
    if hooked(&settings, &program) {
        return Vec::new();
    }
    vec![format!("{AGENT_SETTINGS} of {} {UNCALLED} {program}", post.checkout.display())]
}

fn judged(root: &Path) -> io::Result<Vec<String>> {
    let post = Post::of(root)?;
    let unhooked = unhooked(&post);
    if sources(&post.checkout)? != sources(root)? {
        return Ok(unhooked);
    }
    let held = fs::read_to_string(post.folder.join(PLACED_RECORD));
    if held.is_ok_and(|held| post.record().is_ok_and(|now| now == held)) {
        return Ok(unhooked);
    }
    let (program, checkout) = (post.program(), post.checkout.display());
    let unplaced = format!(
        "the guard {} is missing, was changed, or was built from other sources than {checkout} holds, so sub-agents \
         are not held to the rules as they stand: run `cargo xtask seal` in {checkout}",
        program.display()
    );
    Ok([vec![unplaced], unhooked].concat())
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    judged(root).unwrap_or_else(|error| vec![format!("the guard of the sub-agents cannot be judged: {error}")])
}
