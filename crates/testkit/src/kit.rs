use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_convert::Converter;
use sift_core::passages::Policy;
use sift_core::time::{Clock, Deadline};
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Learned, Lines, Refusal, Request, Scope};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::Files;
pub use sift_sync::convert::drafted;
use sift_sync::source::Source;
use sift_sync::{Plan, Report, sync};

use crate::encoder::at_hand;
use crate::memory::Memory;
use crate::tree::Tree;

pub const NAME: &str = "kit";
pub const NO_MODEL: &str = "no model is set";

pub const VPN: &str =
    "# VPN access\n\nConnect with the wireguard client.\n\n## Windows\n\nInstall the wireguard tunnel service.\n";
pub const MFA: &str = "Codes come from the authenticator app.\n\nA lost phone needs the helpdesk.";
pub const RECORDS: &str = "{\"id\": \"R-1\", \"title\": \"Quartz clocks\", \"abstract\": \"A quartz crystal keeps time.\"}\n{\"_id\": 7, \"name\": \"Tides\", \"body\": [\"The moon pulls.\", \"The sea follows.\"]}\n\n{\"headline\": \"No id\", \"note\": \"the longest string is the text here\"}\n";

pub fn filled() -> Result<Kit, Box<dyn Error>> {
    let kit = Kit::new()?;
    kit.tree.put("notes/vpn.md", VPN);
    kit.tree.put("notes/mfa.txt", MFA);
    kit.tree.put("data/items.jsonl", RECORDS);
    kit.tree.put("skip.bin", "not read");
    kit.tree.put("deep/er/est/note.md", "a note buried deep");
    kit.tree.put("notes/sub/more.txt", "more below the notes");
    Ok(kit)
}

pub fn nameless() -> Result<Kit, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    named("a\0name", files, Arc::new(Tree::default()), clock)
}

fn named(folder: &str, files: Arc<Memory>, tree: Arc<Tree>, clock: Arc<dyn Clock>) -> Result<Kit, Box<dyn Error>> {
    let pool = Pool::start(2, Arc::clone(&clock))?;
    let held = Arc::clone(&files);
    let storage: Arc<dyn Files> = held;
    let collection = Arc::new(Collection::open(storage, Arc::clone(&clock), &PathBuf::from(folder), pool.spare())?);
    Ok(Kit { files, tree, clock, pool, collection, converter: None })
}

pub struct Kit {
    pub files: Arc<Memory>,
    pub tree: Arc<Tree>,
    pub clock: Arc<dyn Clock>,
    pub pool: Pool,
    pub collection: Arc<Collection>,
    pub converter: Option<Arc<dyn Converter>>,
}

impl Kit {
    pub fn new() -> Result<Self, Box<dyn Error>> {
        Self::timed(Arc::new(SystemClock::default()))
    }

    pub fn timed(clock: Arc<dyn Clock>) -> Result<Self, Box<dyn Error>> {
        let files = Arc::new(Memory::from(Arc::clone(&clock)));
        Self::over(files, Arc::new(Tree::default()), clock)
    }

    pub fn over(files: Arc<Memory>, tree: Arc<Tree>, clock: Arc<dyn Clock>) -> Result<Self, Box<dyn Error>> {
        named("store", files, tree, clock)
    }

    pub fn again(&self, files: &Arc<Memory>) -> Result<Self, Box<dyn Error>> {
        Self::over(Arc::clone(files), Arc::clone(&self.tree), Arc::clone(&self.clock))
    }

    pub fn sync(&self) -> Result<Report, Failure> {
        self.synced(Duration::from_secs(60))
    }

    pub fn synced(&self, every: Duration) -> Result<Report, Failure> {
        let plan = plan_of(self, every, None);
        let held = Arc::clone(&self.tree);
        let source: Arc<dyn Source> = held;
        sync(&self.pool, &self.collection, source, plan)
    }

    #[must_use]
    pub fn scopes(&self) -> Vec<Scope> {
        vec![Scope { name: NAME.to_owned(), collection: Arc::clone(&self.collection) }]
    }

    pub fn search(&self, query: &str, size: usize) -> Result<Answer, Refusal> {
        let deadline = Deadline::within(self.clock.as_ref(), Duration::from_secs(30));
        let learned = Learned::default();
        search(&self.pool, &self.scopes(), &Request::one(query, size), deadline, &learned)
    }

    pub fn found(&self, query: &str) -> Result<Vec<String>, Refusal> {
        Ok(self.search(query, 100_000)?.hits.into_iter().map(|hit| hit.at).collect())
    }

    pub fn read(&self, pointer: &str, size: usize) -> Result<Lines, Refusal> {
        read(
            &self.scopes(),
            pointer,
            Excerpt { shape: &View::Lines, size, fields: &[] },
            Deadline::within(self.clock.as_ref(), Duration::from_secs(30)),
        )
    }
}

impl Drop for Kit {
    fn drop(&mut self) {
        let closed = self.pool.close();
        assert!(closed.is_ok(), "{closed:?}");
    }
}

pub fn encoded_sync(kit: &Kit, encoder: &Arc<dyn Encoder>, every: Duration) -> Result<Report, Failure> {
    let plan = plan_of(kit, every, Some(Arc::clone(encoder)));
    let held = Arc::clone(&kit.tree);
    let source: Arc<dyn Source> = held;
    sync(&kit.pool, &kit.collection, source, plan)
}

pub fn synced_from(kit: &Kit, source: Arc<dyn Source>, every: Duration) -> Result<Report, Failure> {
    sync(&kit.pool, &kit.collection, source, plan_of(kit, every, None))
}

pub fn synced_in_order(kit: &Kit, source: Arc<dyn Source>) -> Result<Report, Box<dyn Error>> {
    let pool = Pool::start(1, Arc::clone(&kit.clock))?;
    let report = sync(&pool, &kit.collection, source, plan_of(kit, Duration::from_secs(60), None))?;
    pool.close()?;
    Ok(report)
}

fn plan_of(kit: &Kit, every: Duration, encoder: Option<Arc<dyn Encoder>>) -> Plan {
    let rooms = [2, 1, 1, 1, 1, 1];
    Plan {
        policy: Policy::STANDARD,
        segment_rows: 3,
        segment_bytes: u64::MAX,
        every,
        rooms,
        source: "tree".to_owned(),
        converter: kit.converter.clone(),
        encoder: encoder.map(at_hand),
        dimensions: None,
    }
}
