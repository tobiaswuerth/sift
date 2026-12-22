use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_index::collection::Collection;
use sift_search::answer::{Learned, Request, Scope};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Denying {
    inner: Arc<Memory>,
    lex_reads: Mutex<u32>,
}

impl Space for Denying {}

impl Files for Denying {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut left = locked(&self.lex_reads);
        let watching = path.to_string_lossy().ends_with(".lex") && *left > 0;
        if watching {
            *left = left.saturating_sub(1);
        }
        let refusing = watching && *left == 0;
        drop(left);
        if refusing {
            return Err(Failure::Refused {
                path: path.to_owned(),
                reason: "the words leg was told to fail".to_owned(),
            });
        }
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

#[test]
fn a_filter_past_its_deadline_answers_late_without_the_filter() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\nyear: 2024\n---\nthe gull cries");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let request = Request {
        queries: vec!["gull".to_owned()],
        size: 100_000,
        filter: Some("year = 2024".to_owned()),
        compact: false,
        fields: Vec::new(),
    };
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    assert_eq!(answer.partial.as_deref(), Some("the deadline passed before the answer was whole"));
    Ok(())
}

#[test]
fn a_fields_request_checks_its_names_without_reading_a_column() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\nyear: 2024\n---\nthe gull cries");
    kit.sync()?;
    let files = Arc::new(Denying { inner: Arc::clone(&kit.files), lex_reads: Mutex::new(0) });
    let storage: Arc<dyn Files> = Arc::<Denying>::clone(&files);
    let collection = Arc::new(Collection::open(storage, Arc::clone(&kit.clock), Path::new("store"), Arc::new(Alone))?);
    let scopes = vec![Scope { name: "kit".to_owned(), collection }];
    *locked(&files.lex_reads) = 1;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request {
        queries: vec!["gull".to_owned()],
        size: 100_000,
        filter: None,
        compact: false,
        fields: vec!["year".to_owned()],
    };
    let answer = search(&kit.pool, &scopes, &request, deadline, &Learned::default())?;
    let shown: Vec<&str> =
        answer.hits.iter().flat_map(|hit| hit.fields.iter()).map(|held| held.value.as_str()).collect();
    assert_eq!(shown, ["2024"]);
    assert!(answer.partial.as_deref().is_some_and(|note| !note.contains("no searched collection holds")));
    Ok(())
}
