use std::io::{self, BufWriter, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::Clock;
use sift_infer::journal::Journal;
use sift_infer::listening::{CallerPatience, CallerService, ModelDoor, ModelReception, Runnable, WorkerLog};
use sift_infer::loaded::Loaded;
use sift_infer::tether::LOADING;
use sift_proto::message::{Message, Ticket, VERSION};
use sift_proto::stream::{receive, send};
use sift_testkit::clock::{Still, Ticking, until};
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;
use sift_testkit::vouched::{joined, presented, received};

use crate::Tested;
use crate::rig::{WIDTH, apart, model, row};
use crate::serve::{TOKEN, described, hello};
use crate::tether::{A_MINUTE, CUT, ENDING, Watched};

const BRIEF: Duration = Duration::from_millis(50);
const ALERT: [u8; 7] = [21, 3, 3, 0, 2, 2, 50];

#[derive(Clone, Default)]
pub(crate) struct Told {
    said: Arc<Mutex<Vec<u8>>>,
    grown: Arc<Condvar>,
}

const DROPPED: &str = "sift-model: a caller was dropped: ";

fn drops(said: &[u8]) -> usize {
    String::from_utf8_lossy(said).matches(DROPPED).count()
}

impl Write for Told {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        locked(&self.said).extend_from_slice(buf);
        self.grown.notify_all();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Told {
    pub(crate) fn log(&self) -> WorkerLog {
        Arc::new(Mutex::new(Box::new(self.clone())))
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&locked(&self.said)).into_owned()
    }

    pub(crate) fn dropped(&self) -> usize {
        drops(&locked(&self.said))
    }

    pub(crate) fn await_dropped(&self, wanted: usize, most: Duration) -> Result<(), String> {
        let dropped = drops(&awaited(&self.grown, locked(&self.said), most, |said| drops(said) < wanted));
        if dropped < wanted {
            return Err(format!("{dropped} callers were dropped after {most:?}, not {wanted}: {}", self.text()));
        }
        Ok(())
    }
}

pub(crate) struct Listening {
    pub(crate) address: String,
    pub(crate) told: Told,
    model: Loaded,
    pub(crate) clock: Arc<Still>,
    serving: std::thread::JoinHandle<()>,
}

struct Receiving {
    reception: ModelReception,
    model: Loaded,
    clock: Arc<Still>,
}

fn small() -> Result<Runnable, Box<dyn std::error::Error>> {
    let (_folder, package, model) = model(TinyModel::Qwen3)?;
    Ok(Runnable { model, described: described(&package) })
}

fn receiving(
    patience: CallerPatience,
    log: WorkerLog,
    runnable: Runnable,
) -> Result<Receiving, Box<dyn std::error::Error>> {
    let model = runnable.model.clone();
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let reception = ModelReception { patience, ..received_by(Box::new(runnable), clock, log)? };
    Ok(Receiving { reception, model, clock: still })
}

pub(crate) fn received_by(
    service: Box<dyn CallerService>,
    clock: Arc<dyn Clock>,
    log: WorkerLog,
) -> io::Result<ModelReception> {
    let (ready, journal) = (Arc::new(OnceLock::from(service)), Journal::new(log, Arc::clone(&clock)));
    let patience = CallerPatience::default();
    Ok(ModelReception { ready, token: TOKEN.to_owned(), presented: presented()?, clock, patience, journal })
}

pub(crate) fn listening(callers: usize, patience: CallerPatience) -> Result<Listening, Box<dyn std::error::Error>> {
    listening_with(callers, patience, small()?)
}

pub(crate) fn listening_with(
    callers: usize,
    patience: CallerPatience,
    runnable: Runnable,
) -> Result<Listening, Box<dyn std::error::Error>> {
    let told = Told::default();
    let receiving = receiving(patience, told.log(), runnable)?;
    Ok(Listening::begin(callers, receiving, told)?)
}

pub(crate) fn listening_by(callers: usize, greeting: Arc<dyn Clock>) -> Result<Listening, Box<dyn std::error::Error>> {
    let told = Told::default();
    let Receiving { reception, model, clock } = receiving(CallerPatience::default(), told.log(), small()?)?;
    let reception = ModelReception { clock: greeting, ..reception };
    Ok(Listening::begin(callers, Receiving { reception, model, clock }, told)?)
}

impl Listening {
    fn begin(callers: usize, receiving: Receiving, told: Told) -> io::Result<Self> {
        let Receiving { reception, model, clock } = receiving;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?.to_string();
        let serving = std::thread::spawn(move || reception.receive(&mut listener.incoming().take(callers)));
        Ok(Self { address, told, model, clock, serving })
    }

    pub(crate) fn ended(self) -> Result<String, Box<dyn std::error::Error>> {
        self.serving.join().map_err(|_broke| "the listening thread broke off")?;
        Ok(self.told.text())
    }
}

pub(crate) fn asking(id: u64, rows: &[Vec<u32>]) -> Message {
    Message::Encode { call: Ticket { id, urgent: false, budget_ms: 0 }, rows: rows.to_vec() }
}

pub(crate) fn heard(from: &mut impl Read) -> io::Result<Vec<Message>> {
    let mut found = Vec::new();
    while let Some(message) = receive(from)? {
        found.push(message);
    }
    Ok(found)
}

pub(crate) fn converse(address: &str, said: &[Message]) -> io::Result<Vec<Message>> {
    let mut link = joined(address)?;
    said.iter().try_for_each(|message| send(&mut link, message))?;
    heard(&mut link)
}

fn garbage(address: &str, bytes: &[u8]) -> io::Result<()> {
    let mut link = joined(address)?;
    link.write_all(bytes)?;
    link.cut();
    Ok(())
}

fn assert_vectors(message: Option<&Message>, asked: u64, rows: &[Vec<u32>], loaded: &Loaded) -> Tested {
    let Some(Message::Vectors { id, width, values }) = message else { return Err("vectors".into()) };
    assert_eq!((*id, usize::try_from(*width)?, values.len()), (asked, WIDTH, rows.len().saturating_mul(WIDTH)));
    assert!(apart(values, &loaded.embed(rows)?) < 1e-6);
    Ok(())
}

fn assert_answered(address: &str, loaded: &Loaded) -> Tested {
    let rows = vec![row(&mut Seeded::new(5), 4)?];
    let messages = converse(address, &[hello(), asking(3, &rows), Message::Bye])?;
    assert!(matches!(messages.as_slice(), [Message::Ready(_), Message::Vectors { .. }]), "{messages:?}");
    assert_vectors(messages.get(1), 3, &rows, loaded)
}

#[test]
fn a_broken_caller_is_dropped_and_told_at_once_and_the_next_is_answered() -> Tested {
    let listening = listening(6, CallerPatience::default())?;
    let mut damaged = Vec::new();
    send(&mut damaged, &hello())?;
    let cut = damaged.get(..20).ok_or("a prefix")?.to_vec();
    if let Some(last) = damaged.last_mut() {
        *last ^= 0x01;
    }
    let oversize = [u64::MAX.to_le_bytes().as_slice(), &[0; 8]].concat();
    assert_answered(&listening.address, &listening.model)?;
    for (at, broken) in [oversize, damaged, cut].into_iter().enumerate() {
        garbage(&listening.address, &broken)?;
        until(|| listening.told.dropped() == at.saturating_add(1));
    }
    let wrong = Message::Hello { version: VERSION, token: "wrong".to_owned(), allowance: None };
    let refused = converse(&listening.address, &[wrong])?;
    assert!(matches!(refused.as_slice(), [Message::Failed { id: 0, .. }]), "{refused:?}");
    assert_answered(&listening.address, &listening.model)?;
    let told = listening.told.clone();
    listening.ended()?;
    assert_eq!(told.dropped(), 3, "{}", told.text());
    Ok(())
}

#[test]
fn a_caller_that_speaks_no_tls_is_told_by_an_alert_alone_and_the_worker_says_why_it_left() -> Tested {
    let listening = listening(1, CallerPatience::default())?;
    let mut plain = TcpStream::connect(&listening.address)?;
    plain.set_read_timeout(Some(Duration::from_secs(20)))?;
    send(&mut plain, &hello())?;
    plain.shutdown(Shutdown::Write)?;
    let mut answer = Vec::new();
    let read = plain.read_to_end(&mut answer).err().map(|error| error.kind());
    assert!(matches!(read, None | Some(io::ErrorKind::ConnectionReset)), "{read:?}");
    assert_eq!(answer, ALERT);
    let told = listening.ended()?;
    assert!(told.starts_with("sift-model: a caller was dropped: "), "{told}");
    assert!(!told.contains(TOKEN), "{told}");
    Ok(())
}

#[test]
fn a_caller_that_does_not_greet_in_time_is_dropped() -> Tested {
    let listening = listening(1, CallerPatience { greeting: BRIEF, ..CallerPatience::default() })?;
    let silent = TcpStream::connect(&listening.address)?;
    until(|| listening.told.dropped() == 1);
    drop(silent);
    assert_eq!(listening.ended()?, "sift-model: a caller was dropped: it did not finish the TLS greeting in time\n");
    Ok(())
}

#[test]
fn a_caller_that_greeted_and_asks_nothing_for_too_long_is_dropped() -> Tested {
    let listening = listening(1, CallerPatience { idle: BRIEF, ..CallerPatience::default() })?;
    let mut link = joined(&listening.address)?;
    send(&mut link, &hello())?;
    assert!(matches!(receive(&mut link)?, Some(Message::Ready(_))));
    until(|| listening.told.dropped() == 1);
    assert_eq!(heard(&mut link)?, []);
    listening.ended()?;
    Ok(())
}

#[test]
fn calls_queued_before_the_goodbye_are_all_answered() -> Tested {
    let listening = listening(1, CallerPatience::default())?;
    let rows = vec![row(&mut Seeded::new(9), 5)?];
    let mut said = vec![hello()];
    said.extend((1..=8).map(|id| asking(id, &rows)));
    said.push(Message::Bye);
    let answers = converse(&listening.address, &said)?;
    assert_eq!(answers.len(), 9, "{answers:?}");
    for (at, id) in (1..=8_u64).enumerate() {
        assert_vectors(answers.get(at.saturating_add(1)), id, &rows, &listening.model)?;
    }
    assert_eq!(listening.ended()?, "");
    Ok(())
}

#[test]
fn a_caller_has_five_seconds_to_greet_a_quarter_of_an_hour_to_ask_and_thirty_seconds_to_take_an_answer() {
    let CallerPatience { greeting, idle, reply, .. } = CallerPatience::default();
    let times = [Duration::from_secs(5), Duration::from_mins(15), Duration::from_secs(30)];
    assert_eq!([greeting, idle, reply], times);
}

#[test]
fn a_caller_that_does_not_take_its_answer_holds_the_worker_no_longer_than_the_time_for_it() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let calling = std::thread::spawn(move || joined(&address));
    let mut link = received(listener.accept()?.0)?;
    let silent = calling.join().map_err(|_broke| "the caller broke off")??;
    CallerPatience { reply: BRIEF, ..CallerPatience::default() }.settle(&link)?;
    let kind = link.write_all(&vec![7; 64 << 20]).map_err(|error| error.kind());
    assert!(matches!(kind, Err(io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)), "{kind:?}");
    silent.cut();
    Ok(())
}

struct Torn;

impl Write for Torn {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_worker_whose_log_is_gone_goes_on_after_a_caller_it_could_not_take() -> Tested {
    let log: WorkerLog = Arc::new(Mutex::new(Box::new(Torn)));
    let Receiving { reception, model, .. } = receiving(CallerPatience::default(), log, small()?)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let untaken = std::iter::once(Err(io::ErrorKind::ConnectionAborted.into()));
    let serving = std::thread::spawn(move || reception.receive(&mut untaken.chain(listener.incoming().take(1))));
    assert_answered(&address, &model)?;
    serving.join().map_err(|_broke| "the listening thread broke off".into())
}

pub(crate) fn door(clock: Arc<dyn Clock>, told: &Told) -> Result<ModelDoor, Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(ModelDoor { listener, token: TOKEN.to_owned(), presented: presented()?, clock, log: told.log(), ending: ENDING })
}

#[test]
fn a_listening_worker_announces_its_address_and_is_not_ended_while_nobody_asks_it() -> Tested {
    let (_folder, package, model) = model(TinyModel::ModernBert)?;
    let (told, watched) = (Told::default(), Arc::new(Watched::default()));
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let door = door(clock, &told)?;
    let address = door.listener.local_addr()?.to_string();
    let runnable = Runnable { model: model.clone(), described: described(&package) };
    std::thread::spawn(move || door.serve(|| Ok::<_, io::Error>(runnable)));
    until(|| told.text() == format!("sift-model: answering on {address} with cpu\n"));
    assert!(watched.turned(LOADING.saturating_add(A_MINUTE)));
    let mut link = joined(&address)?;
    send(&mut link, &hello())?;
    assert!(matches!(receive(&mut link)?, Some(Message::Ready(_))));
    let rows = vec![row(&mut Seeded::new(6), 3)?];
    send(&mut link, &asking(3, &rows))?;
    assert_vectors(receive(&mut link)?.as_ref(), 3, &rows, &model)?;
    assert_eq!(told.text(), format!("sift-model: answering on {address} with cpu\n"));
    Ok(())
}

#[test]
fn a_listening_worker_whose_model_does_not_load_in_time_ends_and_loses_no_word_of_it() -> Tested {
    let (told, ticking) = (Told::default(), Ticking::default());
    ticking.tick(A_MINUTE);
    let buffered: WorkerLog = Arc::new(Mutex::new(Box::new(BufWriter::new(told.clone()))));
    let door = ModelDoor { log: buffered, ..door(Arc::new(ticking), &told)? };
    let ended = door.serve(|| {
        until(|| told.text().contains("the model was not loaded within 10 min: the program ends without it\n"));
        Err::<Runnable, _>(io::Error::other(CUT))
    });
    assert_eq!(ended.map_err(|error| error.to_string()), Err(CUT.to_owned()));
    Ok(())
}
