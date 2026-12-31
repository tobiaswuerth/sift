use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_model::checks::CheckRecords;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::memory::Memory;

use crate::parts::{Tested, formula};
use crate::shelf::{Met, NOW, Shelf, names_kept, place_of, text_of};

const HANG: Duration = Duration::from_secs(8);
const TURNS: u32 = 8;
const ORDERS: u32 = 1 << TURNS;
const QUARTER: u32 = ORDERS / 4;

pub(crate) struct Taken<'a> {
    pub(crate) inner: &'a Memory,
    pub(crate) text: String,
    pub(crate) drafts: DraftsLeft,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DraftsLeft {
    Go,
    Stay,
}

impl Space for Taken<'_> {
    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.inner.changed(file)
    }
}

impl Files for Taken<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        if self.drafts == DraftsLeft::Stay {
            return Err(Failure::Barred { path: path.to_owned(), tries: 1 });
        }
        self.inner.remove(path)
    }

    fn rename(&self, _from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.write(to, self.text.as_bytes())?;
        Err(Failure::Denied(to.to_owned()))
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

struct Turned<'a> {
    inner: &'a Memory,
    turn: Mutex<Receiver<()>>,
    ready: Sender<()>,
}

struct Turns {
    turn: Sender<()>,
    ready: Receiver<()>,
}

fn turned(inner: &Memory) -> (Turned<'_>, Turns) {
    let ((turn, turning), (readying, ready)) = (channel(), channel());
    (Turned { inner, turn: Mutex::new(turning), ready: readying }, Turns { turn, ready })
}

fn await_turn(writer: &Turned<'_>) {
    if writer.ready.send(()).is_ok() {
        let given = locked(&writer.turn).recv_timeout(HANG);
        assert_ne!(given, Err(RecvTimeoutError::Timeout), "no turn came");
    }
}

impl Turns {
    fn ready(&self) -> bool {
        let ready = self.ready.recv_timeout(HANG);
        assert_ne!(ready, Err(RecvTimeoutError::Timeout), "the writer hangs");
        ready.is_ok()
    }

    fn step(&self, waits: &mut bool) {
        if *waits {
            *waits = self.turn.send(()).is_ok() && self.ready();
        }
    }
}

impl Space for Turned<'_> {
    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.inner.changed(file)
    }
}

impl Files for Turned<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        await_turn(self);
        self.inner.write(path, bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        await_turn(self);
        self.inner.rename(from, to)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        await_turn(self);
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        await_turn(self);
        self.inner.settle(folder)
    }
}

struct Midway<'a> {
    inner: &'a Memory,
    created: Met<'a>,
}

impl Space for Midway<'_> {
    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        self.inner.changed(file)
    }
}

impl Files for Midway<'_> {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        let draft = self.inner.create(path)?;
        (self.created)(path);
        Ok(draft)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

#[test]
fn a_draft_that_another_worker_has_not_yet_written_into_outlives_a_tidying_and_becomes_its_record() -> Tested {
    let (shelf, folder) = Shelf::holding("shelf")?;
    let other = shelf.put("other", &formula())?;
    let tidied = |draft: &Path| {
        assert_eq!(shelf.check(&other), Ok(()));
        assert_eq!(shelf.rig.memory.length(draft), Ok(0), "the draft was taken for a dead one");
    };
    let midway = Midway { inner: &shelf.rig.memory, created: &tidied };
    shelf.check_in(&midway, &folder, Some(&shelf.records))?;
    assert_eq!(*locked(&shelf.told), []);
    let mut wanted = [place_of(&shelf, &folder), place_of(&shelf, &other)];
    wanted.sort_unstable();
    let kept: Vec<PathBuf> = names_kept(&shelf)?.iter().map(|name| shelf.records.folder.join(name)).collect();
    assert_eq!(kept, wanted);
    Ok(())
}

fn step_in(order: u32, writers: &[Turns; 2]) {
    let mut waits = writers.each_ref().map(Turns::ready);
    assert_eq!(waits, [true, true]);
    let ordered = (0..TURNS).map(|turn| order >> turn & 1);
    for next in ordered.chain((0..TURNS).flat_map(|_left| [0, 1])) {
        let [one, other] = writers;
        let [one_waits, other_waits] = &mut waits;
        if next == 0 { one.step(one_waits) } else { other.step(other_waits) }
    }
}

fn assert_two_writers_leave_the_record_and_say_nothing(orders: Range<u32>) -> Tested {
    let (alone, folder) = Shelf::holding("shelf")?;
    alone.check(&folder)?;
    let wanted = text_of(&alone, &place_of(&alone, &folder))?;
    for order in orders {
        let (shelf, _) = Shelf::holding("shelf")?;
        let told = move |_: &Path, failure: &Failure| assert_eq!(Some(failure), None, "in the order {order:b}");
        let writer = |later: Duration| CheckRecords {
            folder: shelf.records.folder.clone(),
            calendar: std::sync::Arc::new(move || NOW.saturating_add(later)),
            told: Box::new(told),
        };
        let (first, second) = (writer(Duration::ZERO), writer(Duration::from_nanos(1)));
        let ((one, one_turns), (other, other_turns)) = (turned(&shelf.rig.memory), turned(&shelf.rig.memory));
        let checked = std::thread::scope(|scope| {
            let (shelf, folder) = (&shelf, &folder);
            let writing = scope.spawn(move || shelf.check_in(&one, folder, Some(&first)));
            let beside = scope.spawn(move || shelf.check_in(&other, folder, Some(&second)));
            step_in(order, &[one_turns, other_turns]);
            [writing.join().ok(), beside.join().ok()]
        });
        assert_eq!(checked, [Some(Ok(())), Some(Ok(()))], "in the order {order:b}");
        assert_eq!(text_of(&shelf, &place_of(&shelf, &folder))?, wanted, "in the order {order:b}");
        assert_eq!(names_kept(&shelf)?.len(), 1, "in the order {order:b}: {:?}", names_kept(&shelf)?);
    }
    Ok(())
}

#[test]
fn two_writers_of_one_package_leave_its_record_in_the_first_quarter_of_the_orders_they_step_in() -> Tested {
    assert_two_writers_leave_the_record_and_say_nothing(0..QUARTER)
}

#[test]
fn two_writers_of_one_package_leave_its_record_in_the_second_quarter_of_the_orders_they_step_in() -> Tested {
    assert_two_writers_leave_the_record_and_say_nothing(QUARTER..2 * QUARTER)
}

#[test]
fn two_writers_of_one_package_leave_its_record_in_the_third_quarter_of_the_orders_they_step_in() -> Tested {
    assert_two_writers_leave_the_record_and_say_nothing(2 * QUARTER..3 * QUARTER)
}

#[test]
fn two_writers_of_one_package_leave_its_record_in_the_last_quarter_of_the_orders_they_step_in() -> Tested {
    assert_two_writers_leave_the_record_and_say_nothing(3 * QUARTER..ORDERS)
}
