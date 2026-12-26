use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_index::collection::{Collection, MOST_LOSSES};
use sift_search::answer::{Answer, LACKING, Learned, Refusal, Request, Scope};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::lex_name;
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;

use crate::healing::{reopened, two_segments};

type Tested = Result<(), Box<dyn std::error::Error>>;

const PHRASINGS: [&str; 6] =
    ["stripes", "stripes grass", "stripes foam", "stripes zebra", "stripes gull", "stripes harbor"];
const A_BYTE_OF_THE_WORDS: usize = 100;
const DAMAGED: u32 = MOST_LOSSES + 2;
const GULL: &str = "kit/new/gull.md:1-3";
const ZEBRA: &str = "kit/old/zebra.md:1-3";

fn word_files(kit: &Kit) -> Vec<PathBuf> {
    let snapshot = kit.collection.snapshot();
    snapshot.manifest().segments.iter().map(|segment| Path::new("store").join(lex_name(segment.id))).collect()
}

fn hurt(paths: &[PathBuf]) -> Result<Kit, Box<dyn std::error::Error>> {
    let open = reopened(&two_segments()?)?;
    for path in paths {
        open.files.faults.damage(path, A_BYTE_OF_THE_WORDS);
    }
    Ok(open)
}

fn asked(kit: &Kit, scopes: &[Scope]) -> Result<Answer, Refusal> {
    let queries = PHRASINGS.map(str::to_owned).to_vec();
    let request = Request { queries, ..Request::one("", 100_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(&kit.pool, scopes, &request, deadline, &Learned::default())
}

fn sorted(mut found: Vec<String>) -> Vec<String> {
    found.sort_unstable();
    found
}

#[test]
fn a_damaged_file_that_many_phrasings_meet_is_named_once() -> Tested {
    let paths = word_files(&two_segments()?);
    let struck = paths.get(..1).ok_or("a word file")?;
    let open = hurt(struck)?;
    let answer = asked(&open, &open.scopes())?;
    let found: Vec<String> = answer.hits.into_iter().map(|hit| hit.at).collect();
    assert_eq!((found, answer.partial), (vec![GULL.to_owned()], Some(format!("kit {LACKING}"))));
    let named: Vec<Failure> = struck.iter().cloned().map(Failure::Damaged).collect();
    assert_eq!(open.collection.snapshot().damaged(), named);
    Ok(())
}

fn named(kit: &Kit) -> Vec<PathBuf> {
    let snapshot = kit.collection.snapshot();
    let mut named: Vec<PathBuf> = snapshot.damaged().iter().filter_map(Failure::unusable).map(Path::to_owned).collect();
    named.sort_unstable();
    named
}

#[test]
fn two_damaged_files_that_one_search_meets_are_both_named() -> Tested {
    let paths = word_files(&two_segments()?);
    assert_eq!(paths.len(), 2);
    let open = hurt(&paths)?;
    let answer = asked(&open, &open.scopes())?;
    assert_eq!((answer.hits.len(), answer.partial), (0, Some(format!("kit {LACKING}"))));
    assert_eq!(named(&open), paths);
    Ok(())
}

fn copied(kit: &Kit, folder: &Path) -> Result<Scope, Box<dyn std::error::Error>> {
    let files = &kit.files;
    for path in files.faults.paths().iter().filter(|path| path.starts_with("store")) {
        let bytes = files.read(path, 0, files.length(path)?, Deadline::never())?;
        files.write(&folder.join(path.strip_prefix("store")?), &bytes)?;
    }
    let storage: Arc<dyn Files> = Arc::<Memory>::clone(files);
    let collection = Collection::open(storage, Arc::clone(&kit.clock), folder, Arc::new(Alone))?;
    Ok(Scope { name: folder.display().to_string(), collection: Arc::new(collection) })
}

#[test]
fn more_damaged_files_than_a_search_has_tries_are_all_named_by_one_search() -> Tested {
    let kit = two_segments()?;
    let first = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    let folders: Vec<PathBuf> = (0..DAMAGED).map(|number| PathBuf::from(format!("copy-{number}"))).collect();
    let scopes = folders.iter().map(|folder| copied(&kit, folder)).collect::<Result<Vec<_>, _>>()?;
    for folder in &folders {
        kit.files.faults.damage(&folder.join(lex_name(first)), A_BYTE_OF_THE_WORDS);
    }
    let answer = asked(&kit, &scopes)?;
    let lacking: Vec<String> = folders.iter().map(|folder| format!("{} {LACKING}", folder.display())).collect();
    assert_eq!(answer.partial, Some(lacking.join("; ")));
    let lost: Vec<usize> = scopes.iter().map(|scope| scope.collection.snapshot().damaged().len()).collect();
    assert_eq!(lost, vec![1; folders.len()]);
    Ok(())
}

#[test]
fn a_store_without_damage_answers_many_phrasings_whole() -> Tested {
    let open = hurt(&[])?;
    let answer = asked(&open, &open.scopes())?;
    let found = sorted(answer.hits.into_iter().map(|hit| hit.at).collect());
    assert_eq!((found, answer.partial), (vec![GULL.to_owned(), ZEBRA.to_owned()], None));
    assert_eq!(open.collection.snapshot().damaged(), []);
    Ok(())
}
