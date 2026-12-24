#[cfg(unix)]
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};
use sift_core::held::locked;
use sift_testkit::listen::Acceptor;
use sift_testkit::vouched::{self, PaperFiles, papers_in};
use sift_tls::duplex::TlsLink;

use crate::meaning::modelled;
use crate::rig::{Tested, at, json, quiet, sift, worker};
#[cfg(unix)]
use crate::rig::{binary, command_of};

const TOKEN: &str = "tok";
#[cfg(unix)]
const CUT_AFTER: usize = 24;

struct Running {
    child: Child,
    _log: BufReader<ChildStderr>,
}

#[derive(Clone)]
struct Started {
    program: PathBuf,
    package: PathBuf,
    papers: Arc<PaperFiles>,
    running: Arc<Mutex<Vec<Running>>>,
}

impl Started {
    fn anew(&self) -> io::Result<TlsLink> {
        let library = sift_testkit::runtime::library().unwrap_or_default();
        let folder = library.parent().ok_or_else(|| io::Error::other("ORT_DYLIB_PATH names no runtime"))?;
        let mut command = Command::new(&self.program);
        command.args(["--listen", "127.0.0.1:0", "--device", "cpu", "--token", TOKEN]);
        command.arg("--certificate").arg(&self.papers.certificate).arg("--key").arg(&self.papers.key);
        command.arg("--package").arg(&self.package).arg("--runtime").arg(folder);
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
        let mut log = BufReader::new(child.stderr.take().ok_or_else(|| io::Error::other("no log"))?);
        let mut announced = String::new();
        log.read_line(&mut announced)?;
        locked(&self.running).push(Running { child, _log: log });
        let address = announced.split_whitespace().nth(3).unwrap_or_default();
        let link = vouched::joined(address).map_err(|error| io::Error::other(format!("`{announced}`: {error}")))?;
        link.settle(None, None)?;
        Ok(link)
    }

    fn end(&self) {
        for running in locked(&self.running).iter_mut() {
            running.child.kill().ok();
            running.child.wait().ok();
        }
    }

    fn count(&self) -> usize {
        locked(&self.running).len()
    }
}

struct Relay {
    acceptor: Acceptor,
    started: Started,
}

impl Relay {
    fn ending_the_first(package: &Path, papers: PaperFiles) -> Result<Self, Box<dyn std::error::Error>> {
        let (program, papers) = (worker()?, Arc::new(papers));
        let started = Started { program, package: package.to_owned(), papers, running: Arc::default() };
        let serving = started.clone();
        let acceptor = Acceptor::start(move |caller| {
            vouched::received(caller).and_then(|caller| relayed(&caller, &serving)).ok();
        })?;
        Ok(Self { acceptor, started })
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.started.end();
    }
}

fn passed(from: &TlsLink, to: &TlsLink, passes: impl Fn() -> bool) -> io::Result<()> {
    let (mut from, mut to) = (from.clone(), to.clone());
    let mut chunk = [0_u8; 4096];
    loop {
        let count = from.read(&mut chunk)?;
        if count == 0 || !passes() {
            return Ok(());
        }
        to.write_all(chunk.get(..count).unwrap_or_default())?;
    }
}

fn relayed(caller: &TlsLink, started: &Started) -> io::Result<()> {
    caller.settle(None, None)?;
    let first = started.count() == 0;
    let worker = started.anew()?;
    let greeted = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let answered = passed(&worker, caller, || {
                greeted.store(true, Ordering::SeqCst);
                true
            });
            caller.cut();
            answered
        });
        let asked = passed(caller, &worker, || !first || !greeted.load(Ordering::SeqCst));
        if first {
            started.end();
        }
        worker.cut();
        asked
    })
}

fn assert_whole(synced: &Value) {
    let passages = at(synced, "/synced/0/passages");
    assert!(passages.as_u64().is_some_and(|count| count >= 2), "{synced}");
    let told = ["state", "fault", "restarts", "encoded"].map(|name| at(synced, &format!("/synced/0/{name}")));
    assert_eq!(told, [json!("done"), json!(null), json!(1), passages]);
}

#[test]
fn a_sync_outlives_a_model_worker_that_is_ended_in_the_middle_of_its_first_batch() -> Tested {
    let (kit, model) = modelled()?;
    let papers = papers_in(&kit.root)?;
    let certificate = papers.certificate.to_string_lossy().into_owned();
    let relay = Relay::ending_the_first(Path::new(&model), papers)?;
    let worker = format!("{TOKEN}@{}", relay.acceptor.address);
    json(&sift(&kit.home, &["model", &model, "--worker", &worker, "--certificate", &certificate])?)?;
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    assert_whole(&synced);
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/encoded"), at(&synced, "/synced/0/passages"));
    assert_eq!(at(&status, "/collections/0/last_sync/restarts"), json!(1));
    assert_eq!(relay.started.count(), 2);
    quiet(&kit.home)?;
    Ok(())
}

#[cfg(unix)]
fn cut_off_once(folder: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let (program, model) = (folder.join("sift"), folder.join("sift-model"));
    fs::create_dir(folder)?;
    fs::copy(binary(), &program)?;
    let (once, anew, worker) = (folder.join("once"), folder.join("anew"), worker()?);
    let script = format!(
        "#!/bin/sh\nif mkdir '{}'; then\n    dd bs=1 count={CUT_AFTER} 2>/dev/null | '{worker}' \"$@\"\n    exit\nfi\nmkdir '{}'\nexec \
         '{worker}' \"$@\"\n",
        once.display(),
        anew.display(),
        worker = worker.display()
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
    json(&sift(&kit.home, &["model", &model])?)?;
    assert_whole(&json(&command_of(&program, Some(&kit.home), &["sync"]).output()?)?);
    assert!(folder.join("once").is_dir() && folder.join("anew").is_dir());
    quiet(&kit.home)?;
    Ok(())
}
