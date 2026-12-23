use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::json;
use sift_core::held::locked;
use sift_testkit::listen::Acceptor;

use crate::meaning::modelled;
use crate::rig::{Tested, at, json, quiet, sift, worker};

const TOKEN: &str = "tok";

struct Running {
    child: Child,
    _log: BufReader<ChildStderr>,
}

#[derive(Clone)]
struct Started {
    program: PathBuf,
    package: PathBuf,
    running: Arc<Mutex<Vec<Running>>>,
}

impl Started {
    fn anew(&self) -> io::Result<TcpStream> {
        let library = sift_testkit::runtime::library().unwrap_or_default();
        let folder = library.parent().ok_or_else(|| io::Error::other("ORT_DYLIB_PATH names no runtime"))?;
        let mut command = Command::new(&self.program);
        command.args(["--listen", "127.0.0.1:0", "--device", "cpu", "--token", TOKEN]);
        command.arg("--package").arg(&self.package).arg("--runtime").arg(folder);
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
        let mut log = BufReader::new(child.stderr.take().ok_or_else(|| io::Error::other("no log"))?);
        let mut announced = String::new();
        log.read_line(&mut announced)?;
        locked(&self.running).push(Running { child, _log: log });
        let address = announced.split_whitespace().nth(3).unwrap_or_default();
        TcpStream::connect(address).map_err(|error| io::Error::other(format!("`{announced}`: {error}")))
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
    fn ending_the_first(package: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let started = Started { program: worker()?, package: package.to_owned(), running: Arc::default() };
        let serving = started.clone();
        let acceptor = Acceptor::start(move |caller| {
            relayed(&caller, &serving).ok();
        })?;
        Ok(Self { acceptor, started })
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.started.end();
    }
}

fn passed(mut from: &TcpStream, mut to: &TcpStream, passes: impl Fn() -> bool) -> io::Result<()> {
    let mut chunk = [0_u8; 4096];
    loop {
        let count = from.read(&mut chunk)?;
        if count == 0 || !passes() {
            return Ok(());
        }
        to.write_all(chunk.get(..count).unwrap_or_default())?;
    }
}

fn relayed(caller: &TcpStream, started: &Started) -> io::Result<()> {
    let first = started.count() == 0;
    let worker = started.anew()?;
    let greeted = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let answered = passed(&worker, caller, || {
                greeted.store(true, Ordering::SeqCst);
                true
            });
            caller.shutdown(Shutdown::Both).ok();
            answered
        });
        let asked = passed(caller, &worker, || !first || !greeted.load(Ordering::SeqCst));
        if first {
            started.end();
        }
        worker.shutdown(Shutdown::Both).ok();
        asked
    })
}

#[test]
fn a_sync_outlives_a_model_worker_that_is_ended_in_the_middle_of_its_first_batch() -> Tested {
    let (kit, model) = modelled()?;
    let relay = Relay::ending_the_first(Path::new(&model))?;
    let worker = format!("{TOKEN}@{}", relay.acceptor.address);
    json(&sift(&kit.home, &["model", &model, "--worker", &worker])?)?;
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    let passages = at(&synced, "/synced/0/passages");
    assert!(passages.as_u64().is_some_and(|count| count >= 2), "{synced}");
    let told = ["state", "fault", "restarts", "encoded"].map(|name| at(&synced, &format!("/synced/0/{name}")));
    assert_eq!(told, [json!("done"), json!(null), json!(1), passages.clone()]);
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/encoded"), passages);
    assert_eq!(at(&status, "/collections/0/last_sync/restarts"), json!(1));
    assert_eq!(relay.started.count(), 2);
    quiet(&kit.home)?;
    Ok(())
}
