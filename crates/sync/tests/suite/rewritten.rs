use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sift_convert::{Allotment, ConvertFault, Converter, ConverterKind, FILE_CHANGED, TurnEnd, Unfolding};
use sift_proto::converting::Sent;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_sync::{Report, sync};
use sift_testkit::converter::{ConverterFake, FilingConverter, nest, tell_last, turn_after};
use sift_testkit::kit::Kit;

use crate::nested::{Tested, inner, outer, skipped};
use crate::support::plan;

const LARGE: u64 = 65 << 20;
const STAYS: &str = "changed while it was read: sync again; what an earlier sync read of it is still found";
const LOCKED: &str = "is locked by another program";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Moment {
    Hashing,
    Converting,
    Resuming,
    Refusing,
    Locking,
}

struct Copied {
    name: &'static str,
    size: u64,
    moment: Option<Moment>,
    changed: AtomicU64,
    locked: AtomicBool,
}

impl Copied {
    fn at(name: &'static str, size: u64, moment: Option<Moment>) -> Arc<Self> {
        Arc::new(Self { name, size, moment, changed: AtomicU64::new(size), locked: AtomicBool::new(false) })
    }

    fn comes_to(&self, moment: Moment) -> bool {
        self.moment == Some(moment)
    }
}

impl Source for Copied {
    fn list(&self, _folder: &str) -> Result<Listing, Failure> {
        let file = Listed { name: self.name.to_owned(), size: self.size, changed: self.size };
        Ok(Listing { files: vec![file], ..Listing::default() })
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(Failure::Refused { path: PathBuf::from(path), reason: LOCKED.to_owned() });
        }
        if from > 0 && self.comes_to(Moment::Hashing) {
            self.changed.fetch_add(1, Ordering::SeqCst);
        }
        let bytes = vec![b'a'; usize::try_from(self.size.saturating_sub(from).min(most)).unwrap_or(0)];
        Ok(Extract { bytes, stamp: Stamp { size: self.size, changed: self.changed.load(Ordering::SeqCst) } })
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        Some(Path::new("copied").join(path))
    }
}

struct Overwritten {
    held: FilingConverter,
    source: Arc<Copied>,
}

impl Converter for Overwritten {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        self.held.kind(name)
    }

    fn allotment(&self) -> Allotment {
        self.held.allotment()
    }

    fn convert(&self, name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        let resumed = unfolding.terms().after.depth() > 0;
        let end = self.held.convert(name, sent, unfolding);
        if self.source.comes_to(Moment::Locking) {
            self.source.locked.store(true, Ordering::SeqCst);
        }
        let rewritten = if resumed { Moment::Resuming } else { Moment::Converting };
        if self.source.comes_to(rewritten) || self.source.comes_to(Moment::Refusing) {
            self.source.changed.fetch_add(1, Ordering::SeqCst);
        }
        if self.source.comes_to(Moment::Refusing) { Err(ConvertFault::Refused(FILE_CHANGED.to_owned())) } else { end }
    }
}

fn synced(kit: &Kit, fake: &Arc<ConverterFake>, source: &Arc<Copied>) -> Result<Report, Failure> {
    let mut plan = plan(3, Duration::from_secs(60));
    plan.converter =
        Some(Arc::new(Overwritten { held: FilingConverter::new(Arc::clone(fake)), source: Arc::clone(source) }));
    let source: Arc<Copied> = Arc::clone(source);
    sync(&kit.pool, &kit.collection, source, plan)
}

fn archive() -> Tested<(Arc<ConverterFake>, Kit)> {
    let kit = Kit::new()?;
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("aa", "alpha", 1);
    nest(&fake, "big.aa", vec![outer("granite outer"), inner("one.md", "basalt first"), inner("two", "quartz second")]);
    assert_eq!(synced(&kit, &fake, &Copied::at("big.aa", 9, None))?.added, 3);
    nest(&fake, "big.aa", vec![outer("tuff outer"), inner("one.md", "slate first"), inner("two", "marl second")]);
    Ok((fake, kit))
}

fn counts(kit: &Kit, words: &[&str]) -> Tested<Vec<usize>> {
    words.iter().map(|word| Ok(kit.found(word)?.len())).collect()
}

const OLD: [&str; 3] = ["granite", "basalt", "quartz"];
const NEW: [&str; 3] = ["tuff", "slate", "marl"];

#[test]
fn a_large_archive_that_changes_while_it_is_hashed_keeps_all_that_was_read_of_it() -> Tested {
    let (fake, kit) = archive()?;
    let report = synced(&kit, &fake, &Copied::at("big.aa", LARGE, Some(Moment::Hashing)))?;
    assert_eq!((report.removed, report.changed, report.failed), (0, 0, vec![skipped("big.aa", STAYS)]));
    assert_eq!((counts(&kit, &OLD)?, fake.calls().len()), (vec![1, 1, 1], 1));
    let next = synced(&kit, &fake, &Copied::at("big.aa", LARGE, None))?;
    assert_eq!((next.changed, next.failures), (3, 0));
    assert_eq!((counts(&kit, &OLD)?, counts(&kit, &NEW)?), (vec![0, 0, 0], vec![1, 1, 1]));
    Ok(())
}

#[test]
fn a_large_archive_that_changes_while_it_is_converted_keeps_its_own_text_and_the_files_not_read() -> Tested {
    for (last, moment) in [(false, Moment::Converting), (true, Moment::Converting), (false, Moment::Refusing)] {
        let (fake, kit) = archive()?;
        if last {
            tell_last(&fake);
        }
        turn_after(&fake, 1);
        let report = synced(&kit, &fake, &Copied::at("big.aa", LARGE, Some(moment)))?;
        assert_eq!((report.removed, report.changed, report.failed), (0, 1, vec![skipped("big.aa", FILE_CHANGED)]));
        assert_eq!((counts(&kit, &OLD)?, counts(&kit, &NEW)?), (vec![1, 0, 1], vec![0, 1, 0]));
        let next = synced(&kit, &fake, &Copied::at("big.aa", LARGE, None))?;
        assert_eq!((next.changed, next.failures), (2, 0));
        assert_eq!((counts(&kit, &OLD)?, counts(&kit, &NEW)?), (vec![0, 0, 0], vec![1, 1, 1]));
    }
    Ok(())
}

#[test]
fn a_large_archive_that_changes_in_a_later_turn_keeps_its_own_text_and_what_that_turn_read() -> Tested {
    let (fake, kit) = archive()?;
    turn_after(&fake, 1);
    let report = synced(&kit, &fake, &Copied::at("big.aa", LARGE, Some(Moment::Resuming)))?;
    assert_eq!((report.removed, report.changed, report.failed), (0, 2, vec![skipped("big.aa", FILE_CHANGED)]));
    assert_eq!((counts(&kit, &OLD)?, counts(&kit, &NEW)?), (vec![1, 0, 0], vec![0, 1, 1]));
    assert_eq!(synced(&kit, &fake, &Copied::at("big.aa", LARGE, None))?.changed, 1);
    Ok(())
}

#[test]
fn a_large_document_that_changes_while_it_is_read_keeps_the_text_it_had() -> Tested {
    for moment in [Moment::Hashing, Moment::Converting, Moment::Refusing] {
        let kit = Kit::new()?;
        let fake = Arc::new(ConverterFake::new());
        fake.supporting("bb", "beta", 1);
        synced(&kit, &fake, &Copied::at("aaaaaaaaa.bb", 9, None))?;
        assert_eq!(counts(&kit, &["aaaaaaaaa"])?, [1]);
        let report = synced(&kit, &fake, &Copied::at("aaaaaaaaa.bb", LARGE, Some(moment)))?;
        assert_eq!((report.removed, report.failed), (0, vec![skipped("aaaaaaaaa.bb", STAYS)]));
        assert_eq!(kit.collection.snapshot().manifest().documents, 1);
        assert_eq!(synced(&kit, &fake, &Copied::at("aaaaaaaaa.bb", LARGE, None))?.failures, 0);
    }
    Ok(())
}

#[test]
fn a_small_archive_rewritten_while_it_is_converted_gives_the_files_of_the_bytes_that_were_read() -> Tested {
    let (fake, kit) = archive()?;
    let report = synced(&kit, &fake, &Copied::at("big.aa", 10, Some(Moment::Converting)))?;
    assert_eq!((report.changed, report.failures), (3, 0));
    assert_eq!((counts(&kit, &OLD)?, counts(&kit, &NEW)?), (vec![0, 0, 0], vec![1, 1, 1]));
    Ok(())
}

#[test]
fn what_was_converted_of_a_rewritten_file_never_answers_for_a_file_of_the_bytes_it_was_listed_with() -> Tested {
    for nests in [false, true] {
        let kit = Kit::new()?;
        let fake = Arc::new(ConverterFake::new());
        fake.supporting("aa", "alpha", 1);
        let told = |name: &str, word: &str| {
            if nests {
                nest(&fake, name, vec![outer(word)]);
            } else {
                sift_testkit::converter::script(&fake, name, crate::nested::pieces(word));
            }
        };
        told("big.aa", "granite");
        told("twin.aa", "basalt");
        let report = synced(&kit, &fake, &Copied::at("big.aa", LARGE, Some(Moment::Converting)))?;
        assert_eq!((report.added, report.failed), (0, vec![skipped("big.aa", FILE_CHANGED)]));
        assert_eq!(synced(&kit, &fake, &Copied::at("twin.aa", LARGE, None))?.added, 1);
        assert_eq!((counts(&kit, &["granite"])?, kit.found("basalt")?), (vec![0], vec!["kit/twin.aa:1-1".to_owned()]));
    }
    Ok(())
}

#[test]
fn a_large_file_that_cannot_be_looked_at_after_its_reading_keeps_what_was_read_and_says_why() -> Tested {
    let (fake, kit) = archive()?;
    turn_after(&fake, 1);
    let report = synced(&kit, &fake, &Copied::at("big.aa", LARGE, Some(Moment::Locking)))?;
    assert_eq!((report.removed, report.failures), (0, 1));
    assert!(report.failed.first().is_some_and(|failed| failed.reason.contains(LOCKED)));
    assert_eq!((counts(&kit, &OLD)?, counts(&kit, &NEW)?), (vec![1, 0, 1], vec![0, 1, 0]));
    Ok(())
}
