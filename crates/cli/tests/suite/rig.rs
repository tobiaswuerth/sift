use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};

use serde_json::Value;
use sift_testkit::clock::until;
use sift_testkit::homes;
pub(crate) use sift_testkit::listen::NO_LISTENER;
use sift_testkit::programs::{CONVERT_WORKER, Companion, MODEL_WORKER};
use tempfile::TempDir;

const PATIENCE: u32 = 8_000;

pub(crate) type Tested = Result<(), Box<dyn Error>>;

pub(crate) struct Sandbox {
    _folder: TempDir,
    pub(crate) root: PathBuf,
    pub(crate) home: PathBuf,
    pub(crate) notes: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        quiet(&self.home).ok();
        dismiss(&self.root).ok();
    }
}

fn dismiss(folder: &Path) -> Result<(), std::io::Error> {
    if folder.join("door.json").is_file() {
        quiet(folder)?;
    }
    if folder.join("agent.door").is_file() {
        end_agent(folder)?;
    }
    for held in fs::read_dir(folder)? {
        let path = held?.path();
        if path.is_dir() {
            dismiss(&path)?;
        }
    }
    Ok(())
}

pub(crate) fn end_agent(folder: &Path) -> Result<Output, std::io::Error> {
    command(None, &["agent", "--end", "--folder", &text(folder)]).output()
}

pub(crate) fn waited(holds: impl Fn() -> bool) {
    let polls = Cell::new(0_u32);
    until(|| {
        polls.set(polls.get().saturating_add(1));
        holds() || polls.get() > PATIENCE
    });
}

fn released(home: &Path) -> bool {
    fs::File::open(home.join("LOCK")).is_err_and(|_| true)
        || fs::File::open(home.join("LOCK")).is_ok_and(|file| file.try_lock_shared().is_ok())
}

pub(crate) fn quiet(home: &Path) -> Result<(), std::io::Error> {
    sift(home, &["stop"])?;
    waited(|| !home.join("door.json").exists() && released(home));
    Ok(())
}

pub(crate) fn let_leave(engine: &mut Child, home: &Path) {
    if !home.join("door.json").exists() {
        let engine = RefCell::new(engine);
        waited(|| engine.borrow_mut().try_wait().is_ok_and(|ended| ended.is_some()));
    }
}

fn packaged() -> Option<String> {
    std::env::var("SIFT_PACKAGED").ok()
}

pub(crate) fn binary() -> PathBuf {
    let packaged = packaged().map(|path| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        root.join(format!("{path}{}", std::env::consts::EXE_SUFFIX))
    });
    packaged.unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_sift")))
}

fn beside(companion: &Companion, name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let path = binary().with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if path.is_file() {
        return Ok(path);
    }
    if packaged().is_some() {
        return Err(format!("the package lacks {name}: {} is not there", path.display()).into());
    }
    let source = companion.found()?;
    let holding = path.with_file_name(format!("{name}-{}{}", std::process::id(), std::env::consts::EXE_SUFFIX));
    fs::copy(&source, &holding)?;
    if fs::rename(&holding, &path).is_err() && !path.is_file() {
        return Err(format!("{name} could not be put beside the command for the tests").into());
    }
    drop(fs::remove_file(&holding));
    Ok(path)
}

pub(crate) fn worker() -> Result<PathBuf, Box<dyn Error>> {
    beside(&MODEL_WORKER, "sift-model")
}

pub(crate) fn converter() -> Result<PathBuf, Box<dyn Error>> {
    beside(&CONVERT_WORKER, "sift-convert")
}

pub(crate) fn pdf_library() -> Result<(), Box<dyn Error>> {
    if packaged().is_some() {
        return Ok(());
    }
    let name = format!("{}pdfium{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let path = binary().with_file_name(&name);
    if path.is_file() {
        return Ok(());
    }
    let source = sift_testkit::pdfium::library().ok_or("PDFIUM_DYLIB_PATH names no library")?;
    let holding = path.with_file_name(format!("{}-{name}", std::process::id()));
    fs::copy(source, &holding)?;
    if fs::rename(&holding, &path).is_err() && !path.is_file() {
        return Err("the PDF library could not be put beside the command for the tests".into());
    }
    drop(fs::remove_file(&holding));
    Ok(())
}

pub(crate) fn configure_runtime(home: &Path) -> Result<(), Box<dyn Error>> {
    if home.join("sift.toml").exists() {
        return Ok(());
    }
    let Some(library) = sift_testkit::runtime::library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    let folder = library.parent().ok_or("the runtime library has a folder")?;
    fs::create_dir_all(home)?;
    let written = format!("[runtime]\nlibrary = '{}'\n", folder.to_string_lossy());
    fs::write(home.join("sift.toml"), written)?;
    Ok(())
}

fn without_section(settings: &str, head: &str) -> String {
    let mut inside = false;
    let kept = |line: &&str| {
        inside = if line.starts_with('[') { *line == head } else { inside };
        !inside
    };
    settings.lines().filter(kept).collect::<Vec<_>>().join("\n")
}

pub(crate) fn set_section(home: &Path, section: &str, written: &str) -> Result<(), std::io::Error> {
    let (file, head) = (home.join("sift.toml"), format!("[{section}]"));
    fs::create_dir_all(home)?;
    let settings = if file.is_file() { fs::read_to_string(&file)? } else { String::new() };
    fs::write(file, format!("{}\n\n{head}\n{written}\n", without_section(&settings, &head)))
}

pub(crate) fn set_package(home: &Path, section: &str, package: &str) -> Result<(), std::io::Error> {
    set_section(home, section, &format!("package = '{package}'"))
}

pub(crate) fn sandbox() -> Result<Sandbox, std::io::Error> {
    converter().map_err(|unplaced| std::io::Error::other(unplaced.to_string()))?;
    let folder = tempfile::tempdir()?;
    let root = folder.path().to_owned();
    let notes = root.join("notes");
    fs::create_dir_all(&notes)?;
    fs::write(notes.join("harbor.md"), "# Harbor\n\namber basalt cedar delta ember fjord.\n")?;
    fs::write(notes.join("valley.md"), "# Valley\n\nwillow yarrow zephyr anchor beacon canyon.\n")?;
    Ok(Sandbox { home: root.join("home"), notes, root, _folder: folder })
}

pub(crate) fn agent_of(home: &Path) -> PathBuf {
    home.with_file_name("agent")
}

pub(crate) fn command(home: Option<&Path>, arguments: &[&str]) -> Command {
    command_of(&binary(), home, arguments)
}

pub(crate) fn command_of(program: &Path, home: Option<&Path>, arguments: &[&str]) -> Command {
    let mut command = Command::new(program);
    if packaged().is_some() {
        homes::bare(&mut command);
    }
    homes::sealed(&mut command);
    if let Some(home) = home {
        command.env("SIFT4_AGENT", agent_of(home)).arg("--home").arg(home);
    }
    command.args(arguments);
    command
}

pub(crate) fn sift(home: &Path, arguments: &[&str]) -> Result<Output, std::io::Error> {
    command(Some(home), arguments).output()
}

pub(crate) fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(crate) fn led(home: &Path) -> String {
    format!("sift --home \"{}\"", home.display())
}

pub(crate) fn hinted(said: &str, home: &Path) -> String {
    format!("{said}\nsift: a call for this home begins with `{}`", led(home))
}

pub(crate) fn json(output: &Output) -> Result<Value, Box<dyn Error>> {
    if output.status.code() != Some(0) {
        let (told, said) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return Err(format!("exit {:?}: {said}{told}", output.status.code()).into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

pub(crate) fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

pub(crate) fn refused(output: &Output) -> (Option<i32>, String) {
    (output.status.code(), String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

pub(crate) fn hits(answer: &Value) -> Vec<String> {
    let listed = answer.get("hits").and_then(Value::as_array).cloned().unwrap_or_default();
    listed.iter().filter_map(|hit| hit.get("at").and_then(Value::as_str)).map(str::to_owned).collect()
}
