use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_convert::Converter;
use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::segment::Derived;
use sift_proto::readout::Readout;
use sift_store::failure::Failure;
use sift_store::manifest::Conversion;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::{Plan, ROOMS, sync, watched};
use sift_testkit::converter::{ConverterFake, nest};
use sift_testkit::gated::Gated;
use sift_testkit::kit::drafted;
use sift_testkit::latch::Latch;
use sift_testkit::tree::Tree;

use crate::nested::raw;
use crate::rests::{ROUNDS, await_in_time, listed, live_rows, text};
use crate::rig::{Rig, sealed};
use crate::support::plan;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LIMIT: Duration = Duration::from_secs(4);
const BLANK: &str = "  \n";
const LATE: &str = "docs/late.txt";
const PACK: &str = "docs/late.aa";
const PACKED: &str = "the bytes of the pack";
const MORE: &str = "other/more.txt";

fn content_of(rig: &Rig, path: &str) -> Result<ContentHash, Box<dyn std::error::Error>> {
    let known = rig.collection.snapshot().catalog().get(rig.collection.working(), path)?;
    let known = known.ok_or("the document is not in the catalog")?;
    Ok(*known.state.content().ok_or("the document holds no text")?)
}

fn copies_of(rig: &Rig, path: &str) -> Result<usize, Box<dyn std::error::Error>> {
    Ok(rig.collection.snapshot().places(rig.collection.working(), &content_of(rig, path)?)?.len())
}

fn eight_segments_with_a_blank_text(rig: &Rig, blank: ContentHash, convert: Option<&Conversion>) -> Tested {
    for number in 1..9 {
        let mut drafts = vec![(ContentHash::of(text(number).as_bytes()), text(number))];
        drafts.extend((number == 1).then(|| (blank, String::new())));
        let drafts = drafts.into_iter().map(|(content, held)| Derived {
            convert: convert.cloned(),
            ..drafted(content, plain(&held), &[], Policy::STANDARD)
        });
        sealed(&rig.collection, drafts.collect())?;
    }
    assert_eq!(live_rows(&rig.collection), [1; 8]);
    let places = rig.collection.snapshot().places(rig.collection.working(), &blank)?;
    assert_eq!(places.len(), 1);
    Ok(())
}

#[test]
fn a_merge_that_left_out_a_blank_text_is_made_again_once_a_document_holds_that_text() -> Tested {
    let rig = Rig::new()?;
    eight_segments_with_a_blank_text(&rig, ContentHash::of(BLANK.as_bytes()), None)?;
    rig.tree.put(LATE, BLANK);
    let gate = Arc::new(Gated::holding(Arc::clone(&rig.tree), LATE));
    let (opened, collection) = (Arc::clone(&gate), Arc::clone(&rig.collection));
    let hook = move || {
        opened.open();
        await_in_time(|| listed(&collection, LATE));
        Ok(())
    };
    rig.files.arm(".lex", 0, Box::new(hook));
    let report = sync(&rig.pool, &rig.collection, gate, plan(10, Duration::from_millis(1)))?;
    assert_eq!((report.added, report.failures), (1, 0));
    assert_eq!((live_rows(&rig.collection), copies_of(&rig, LATE)?), (vec![8], 1));
    Ok(())
}

fn unpacking() -> Plan {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("aa", "alpha", 1);
    nest(&fake, "late.aa", vec![Readout::of(Vec::new()), raw("a.txt", b"granite two")]);
    let converter: Arc<dyn Converter> = fake;
    Plan { converter: Some(converter), rooms: ROOMS, ..plan(10, Duration::from_millis(1)) }
}

struct Parting {
    gated: Gated,
    pack: Latch,
}

impl Source for Parting {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.gated.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == PACK {
            self.pack.closed_after(LIMIT);
        }
        self.gated.read(path, from, most)
    }
}

fn assert_kept(rig: &Arc<Rig>, parting: &Arc<Parting>) -> Tested {
    let rounds = Arc::new(AtomicUsize::new(0));
    let (nested, heard, opened, begun) = (Arc::clone(rig), Arc::clone(&rounds), Arc::clone(parting), rig.tree.reads());
    let hook = move || {
        opened.pack.release();
        await_in_time(|| nested.tree.reads() > begun);
        let read = heard.load(Ordering::SeqCst);
        await_in_time(|| heard.load(Ordering::SeqCst) > read.saturating_add(ROUNDS));
        let open = move || {
            opened.gated.open();
            Ok(())
        };
        nested.files.arm("MANIFEST", 0, Box::new(open));
        Ok(())
    };
    rig.files.arm(".lex", 0, Box::new(hook));
    let hear = |_| {
        rounds.fetch_add(1, Ordering::SeqCst);
    };
    let source: Arc<dyn Source> = Arc::<Parting>::clone(parting);
    let report = watched(&rig.pool, &rig.collection, source, unpacking(), &hear)?;
    assert_eq!((report.added, report.failures), (3, 0));
    let mut live = live_rows(&rig.collection);
    live.sort_unstable();
    assert_eq!((live, copies_of(rig, PACK)?, content_of(rig, PACK)?), (vec![2, 8], 1, pack_content()?));
    Ok(())
}

fn pack_content() -> Result<ContentHash, Box<dyn std::error::Error>> {
    let rig = Rig::staffed(3)?;
    rig.tree.put(PACK, PACKED);
    sync(&rig.pool, &rig.collection, Arc::<Tree>::clone(&rig.tree), unpacking())?;
    content_of(&rig, PACK)
}

fn parting(rig: &Rig) -> Result<Arc<Parting>, Box<dyn std::error::Error>> {
    eight_segments_with_a_blank_text(rig, pack_content()?, Some(&Conversion { name: "alpha".to_owned(), version: 1 }))?;
    rig.tree.put(PACK, PACKED);
    rig.tree.put(MORE, "basalt");
    let gated = Gated::holding(Arc::clone(&rig.tree), MORE);
    Ok(Arc::new(Parting { gated, pack: Latch::default() }))
}

#[test]
fn a_merge_keeps_a_blank_text_that_a_document_not_yet_published_was_found_to_repeat() -> Tested {
    let rig = Rig::staffed(3)?;
    let parting = parting(&rig)?;
    parting.pack.release();
    assert_kept(&rig, &parting)
}

#[test]
fn a_merge_keeps_a_blank_text_that_a_document_is_found_to_repeat_while_it_runs() -> Tested {
    let rig = Rig::staffed(3)?;
    let parting = parting(&rig)?;
    assert_kept(&rig, &parting)
}
