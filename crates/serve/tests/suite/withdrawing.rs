use std::fs;
use std::io::{self, BufReader, Read};
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use sift_core::held::Asker;
use sift_core::num::far;
use sift_core::time::Clock;
use sift_encode::ASKER_LEFT;
use sift_engine::call::{Call, Syncing, Wait};
use sift_engine::config::{ModelChoice, Origin, Remote};
use sift_engine::engine::Engine;
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_serve::host::{Given as Opened, Host};
use sift_serve::mcp::{MCP_DRAIN, serve};
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::{FAKE_WIDTH, Fake, Manner};
use sift_testkit::latch::Latch;
use sift_testkit::programs::CONVERT_WORKER;
use sift_testkit::scripted::WorkerScript;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::wire::{Shared, request};
use sift_testkit::worker::Serving;
use tempfile::TempDir;

use crate::far::remote;
use crate::mcp::called;
use crate::raw::{answer, drained, head, sent, talked};
use crate::rig::{Engines, Hosted, Tested, at, caller, door_of, folders, json as parsed, options};

const LONGEST_HOLD: Duration = Duration::from_secs(20);
const MOST_CALLS: usize = 64;
const SEED: u64 = 0x5eed_0749;
const HOSTILE: u64 = 120;
const SOUND: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const TAKEN: &str = r#"{"withdrawn":true}"#;
const NOT_OPEN: &str = r#"{"withdrawn":false}"#;
const SYNCED_PATIENCE: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Holding {
    reads: AtomicUsize,
    released: Latch,
}

impl Far for Holding {
    fn call(&self, _: &Remote, call: &Call, _: CallWait, _: &Asker) -> Result<Reply, Fault> {
        if matches!(call, Call::Read(_)) {
            self.reads.fetch_add(1, Ordering::SeqCst);
            assert!(!self.released.closed_after(LONGEST_HOLD), "the reads were never released");
        }
        Err(Fault::Unreachable("nobody is there".to_owned()))
    }
}

struct Waiting {
    _host: Host,
    engine: Arc<Engine>,
    home: Home,
    address: String,
    token: String,
    served: Serving,
    time: Arc<Still>,
    holding: Arc<Holding>,
    _dir: TempDir,
}

fn widened(folder: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let recipe = folder.join("package.json");
    let written = fs::read_to_string(&recipe)?;
    let wide = written.replace("\"width\":16,", &format!("\"width\":{FAKE_WIDTH},"));
    if wide == written {
        return Err("the tiny model states a width of 16".into());
    }
    Ok(fs::write(recipe, wide)?)
}

fn waiting() -> Result<Waiting, Box<dyn std::error::Error>> {
    let time = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&time);
    let dir = tempfile::tempdir()?;
    let home = Home::new(&dir.path().join("home"), Arc::new(Disk::from(Arc::clone(&clock))), clock);
    let notes = dir.path().join("notes");
    fs::create_dir_all(&notes)?;
    fs::write(notes.join("a.md"), "amber cedar")?;
    let package = packaged(dir.path(), TinyModel::Qwen3)?;
    let mut config = folders(&[("notes", &notes)]);
    config.collections.insert("far".to_owned(), Origin::Remote(remote("127.0.0.1:1", "t")));
    config.model = ModelChoice::Package(package.clone());
    home.write(&config)?;
    widened(&package)?;
    let paused = Fake::with("m", Manner { pausing_at: Some(1), ..Manner::default() });
    let served = Serving::with("tok", WorkerScript::new(paused))?;
    let site = served.site("this machine");
    let mut chosen = options();
    chosen.agent = Arc::new(move || (site.join)());
    chosen.pulse = served.pulse();
    chosen.converter = CONVERT_WORKER.found()?;
    let holding = Arc::new(Holding::default());
    let far: Arc<dyn Far> = Arc::<Holding>::clone(&holding);
    let engine = Arc::new(Engine::open(home.clone(), chosen, far)?);
    let collections = vec!["notes".to_owned()];
    engine.call(&Call::Sync(Syncing { collections, wait: Wait::Meaning, patience: SYNCED_PATIENCE }))?;
    assert_eq!(served.asked().len(), 1, "the sync encoded its one passage in one call");
    let host = Host::open_given(&engine, Opened::loopback()?)?;
    let (address, token) = door_of(&home)?;
    Ok(Waiting { _host: host, engine, home, address, token, served, time, holding, _dir: dir })
}

fn posted(path: &str, token: &str, fields: &str, body: &str) -> Vec<u8> {
    let fields = format!("{fields}Content-Length: {}\r\n", body.len());
    format!("{}{body}", head(&format!("POST {path} HTTP/1.1"), token, &fields)).into_bytes()
}

fn named(id: &str) -> String {
    format!("sift-call: {id}\r\n")
}

impl Waiting {
    fn searching(&self, fields: &str) -> Result<TcpStream, Box<dyn std::error::Error>> {
        let body = r#"{"query": "amber", "collections": ["notes"]}"#;
        let asked = posted("/v1/search", &self.token, fields, body);
        let stream = sent(&self.address, &asked)?;
        until(|| self.served.asked().iter().any(|call| call.search));
        Ok(stream)
    }

    fn withdraw(&self, token: &str, fields: &str) -> io::Result<(u16, String)> {
        let got = talked(&self.address, &posted("/v1/withdraw", token, fields, ""))?;
        let got = answer(&got);
        Ok((got.status, String::from_utf8_lossy(&got.body).into_owned()))
    }

    fn status(&self) -> io::Result<u16> {
        Ok(request(&self.address, "/v1/status", Some(&self.token), "{}")?.status)
    }

    fn assert_withdrawn(&self, id: &str, wanted: &str) -> Tested {
        assert_eq!(self.withdraw(&self.token, &named(id))?, (200, wanted.to_owned()), "{id}");
        Ok(())
    }
}

fn assert_taken_back(stream: &TcpStream) -> Tested {
    let got = answer(&drained(stream)?);
    let said = at(&parsed(&got.body)?, "/error");
    assert_eq!((got.status, said), (400, ASKER_LEFT.to_owned()));
    Ok(())
}

#[test]
fn a_search_that_waits_for_its_model_is_taken_back_by_its_id_and_by_nothing_else() -> Tested {
    let waiting = waiting()?;
    let search = waiting.searching(&named(SOUND))?;
    assert_eq!(waiting.withdraw("another", &named(SOUND))?.0, 401);
    assert_eq!(waiting.withdraw(&waiting.token, "")?, (200, NOT_OPEN.to_owned()));
    for other in ["ffff".to_owned(), format!("{SOUND}0"), "not hex".to_owned()] {
        waiting.assert_withdrawn(&other, NOT_OPEN)?;
    }
    search.set_nonblocking(true)?;
    let early = search.peek(&mut [0_u8; 1]).map_err(|error| error.kind());
    assert_eq!(early, Err(io::ErrorKind::WouldBlock), "none of those withdrawals ended it");
    search.set_nonblocking(false)?;
    waiting.assert_withdrawn(SOUND, TAKEN)?;
    assert_taken_back(&search)?;
    waiting.assert_withdrawn(SOUND, NOT_OPEN)?;
    Ok(())
}

#[test]
fn a_call_with_no_id_or_an_unsound_one_cannot_be_taken_back() -> Tested {
    for id in [format!("{SOUND}0"), "xyz".to_owned(), String::new()] {
        let waiting = waiting()?;
        let fields = if id.is_empty() { String::new() } else { named(&id) };
        let search = waiting.searching(&fields)?;
        assert_eq!(waiting.withdraw(&waiting.token, &fields)?, (200, NOT_OPEN.to_owned()), "{id}");
        waiting.served.resume();
        assert_eq!(answer(&drained(&search)?).status, 200, "{id}");
    }
    Ok(())
}

#[test]
fn a_withdrawal_is_served_while_every_place_is_taken_and_frees_the_place_of_its_call() -> Tested {
    let waiting = waiting()?;
    let search = waiting.searching(&named(SOUND))?;
    let body = r#"{"pointers": ["far/a.md"]}"#;
    let read = posted("/v1/read", &waiting.token, "", body);
    let others: Vec<TcpStream> = (1..MOST_CALLS).map(|_| sent(&waiting.address, &read)).collect::<Result<_, _>>()?;
    until(|| waiting.holding.reads.load(Ordering::SeqCst) == others.len());
    assert_eq!(waiting.status()?, 503);
    waiting.assert_withdrawn(SOUND, TAKEN)?;
    assert_taken_back(&search)?;
    until(|| waiting.status().is_ok_and(|status| status == 200));
    waiting.holding.released.release();
    for other in others {
        assert_eq!(answer(&drained(&other)?).status, 200);
    }
    Ok(())
}

fn hostile_field(rng: &mut Seeded) -> Vec<u8> {
    let value = match rng.below(5) {
        0 => {
            let count = far(rng.below(200));
            rng.bytes(count).into_iter().filter(|byte| !matches!(byte, b'\r' | b'\n')).collect()
        }
        1 => "a".repeat(far(rng.below(6_000))).into_bytes(),
        2 => rng.words(3).into_bytes(),
        3 => format!("{SOUND}\r\nsift-call: {SOUND}").into_bytes(),
        _ => Vec::new(),
    };
    [b"sift-call: ".as_slice(), &value, b"\r\n"].concat()
}

#[test]
fn hostile_withdrawals_are_answered_or_refused_and_the_door_goes_on() -> Tested {
    let door = Hosted::new()?;
    let mut rng = Seeded::new(SEED);
    for case in 0..HOSTILE {
        let mut raw =
            format!("POST /v1/withdraw HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\n", door.token).into_bytes();
        for _ in 0..rng.below(3) {
            raw.extend(hostile_field(&mut rng));
        }
        raw.extend(b"Content-Length: 0\r\n\r\n");
        let got = answer(&talked(&door.address, &raw)?);
        let body = String::from_utf8_lossy(&got.body).into_owned();
        let sound = got.status == 200 && body == NOT_OPEN;
        let refused = (400..500).contains(&got.status);
        assert!(sound || refused, "case {case}: {} {body}", got.status);
    }
    assert_eq!(door.value("/v1/status", "{}")?.0, 200);
    Ok(())
}

struct Stepped<Step: FnMut() -> Option<String>> {
    step: Step,
    ready: io::Cursor<Vec<u8>>,
}

impl<Step: FnMut() -> Option<String>> Read for Stepped<Step> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.ready.read(buf)?;
        if count > 0 {
            return Ok(count);
        }
        let Some(line) = (self.step)() else { return Ok(0) };
        self.ready = io::Cursor::new(format!("{line}\n").into_bytes());
        self.ready.read(buf)
    }
}

fn cancel(id: u64) -> String {
    json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": id } }).to_string()
}

#[test]
fn a_cancel_through_mcp_ends_the_engines_search_and_writes_no_response() -> Tested {
    let waiting = waiting()?;
    let (out, mut step) = (Shared::default(), 0_u32);
    let written = out.clone();
    let lines = || {
        step = step.saturating_add(1);
        match step {
            1 => Some(called(1, "collections", &json!({}))),
            2 => {
                until(|| written.text().contains('\n'));
                Some(cancel(1))
            }
            3 => Some(called(2, "search", &json!({ "query": "amber", "collections": ["notes"] }))),
            4 => {
                until(|| waiting.served.asked().iter().any(|call| call.search));
                waiting.time.advance(Duration::from_secs(1));
                assert_eq!(waiting.engine.idle(), Duration::ZERO, "the search is under way");
                Some(cancel(2))
            }
            _ => {
                until(|| {
                    waiting.time.advance(Duration::from_secs(1));
                    waiting.engine.idle() > Duration::ZERO
                });
                None
            }
        }
    };
    let mut input = BufReader::new(Stepped { step: lines, ready: io::Cursor::default() });
    let calling = Arc::new(caller(&waiting.home, &Engines::new()));
    serve(&calling, &mut input, Box::new(out.clone()), MCP_DRAIN)?;
    let answered: Vec<Value> = out.text().lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    let ids: Vec<Option<u64>> = answered.iter().map(|one| one.get("id").and_then(Value::as_u64)).collect();
    assert_eq!(ids, [Some(1)]);
    Ok(())
}
