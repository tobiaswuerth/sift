use std::sync::Arc;
use std::time::Duration;

use sift_core::num::at;
use sift_core::passages::Policy;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_index::stream::{Allowance, Pouring, Sink, write};
use sift_index::vectors::{Clustering, Extent};
use sift_sched::pool::Pool;
use sift_search::answer::{Learned, Offer, Request, Scope};
use sift_search::search;
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, vector_name};
use sift_sync::merge::{Fold, folded};
use sift_sync::source::Source;
use sift_sync::{Plan, sync};
use sift_testkit::encoder::{Fake, Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};
use sift_testkit::tree::Tree;

type Tested = Result<(), Box<dyn std::error::Error>>;

const SHEETS: u32 = 13;
const SHEET_ROWS: u32 = 128;
const PLANTED: [&str; 4] = ["kit/car.md:4-6", "kit/fresh.md:4-6", "kit/other.md:4-6", "kit/wheels.md:4-6"];
const HIDDEN: &str = "kit/other.md:4-6";

pub(crate) fn sheet(kind: &str, sections: u32) -> String {
    let headed: Vec<String> = (0..sections).map(|number| format!("# {kind}{number}\n\n{kind}{number}\n\n")).collect();
    format!("---\ntype: {kind}\n---\n{}", headed.concat())
}

fn planted(kind: &str, cars: usize) -> String {
    format!("---\ntype: {kind}\n---\n# car\n\n{}\n", vec!["car"; cars].join(" "))
}

pub(crate) struct Plain<'a> {
    pub(crate) collection: &'a Collection,
    pub(crate) name: String,
    pub(crate) span: Extent,
    pub(crate) codes: Vec<u8>,
}

pub(crate) fn refiled(kit: &Kit, write: impl Fn(&Plain<'_>) -> Result<Imprint, Failure>) -> Tested {
    let collection = &kit.collection;
    let turn = collection.turn();
    let snapshot = turn.snapshot();
    let mut manifest = snapshot.manifest().clone();
    for (part, segment) in snapshot.parts().iter().zip(&mut manifest.segments) {
        let plain = part.vectors.first().ok_or("its vectors")?;
        let span = Extent { first: 0, rows: plain.rows(), width: plain.width() };
        let codes = plain.codes(collection.bulk(), 0..span.rows)?;
        let id = collection.fresh();
        let whole = Plain { collection, name: vector_name(part.opened.id, id), span, codes };
        let imprint = write(&whole)?;
        collection.files().promote(&whole.name)?;
        segment.parts = vec![Attached { id, first: 0, rows: span.rows, imprint }];
    }
    turn.publish(manifest)?;
    Ok(())
}

pub(crate) fn synced_whole(kit: &Kit) -> Tested {
    let pool = Pool::start(1, Arc::clone(&kit.clock))?;
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows: 10_000,
        segment_bytes: u64::MAX,
        every: Duration::from_secs(600),
        rooms: [2, 1, 1, 1, 1, 1],
        source: "tree".to_owned(),
        converter: None,
        encoder: None,
        dimensions: None,
        readers: None,
        left_out: sift_sync::LeftOutPassages::Stay,
    };
    sync(&pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan)?;
    Ok(pool.close()?)
}

fn file_by_cluster(kit: &Kit, allowance: Allowance) -> Tested {
    refiled(kit, |Plain { collection, name, span, codes }| {
        let pour = |mut sink: &mut Sink<'_>| codes.chunks_exact(at(span.width)).try_for_each(&mut sink);
        let pouring = Pouring { collection, io: collection.bulk(), name, span: *span, allowance };
        write(&pouring, &pour).map(|poured| poured.imprint)
    })
}

pub(crate) fn merge_but(kit: &Kit, kept: &[u64]) -> Result<u64, Box<dyn std::error::Error>> {
    let snapshot = kit.collection.snapshot();
    let ids = snapshot.parts().iter().map(|part| part.opened.id).filter(|id| !kept.contains(id));
    let fresh: Vec<u64> = ids.collect();
    if fresh.len() > 1 && !folded(&kit.collection, &Fold::Merge(fresh), &|_| false)? {
        return Err("the segments did not merge".into());
    }
    let merged = kit.collection.snapshot();
    let one = merged.parts().iter().map(|part| part.opened.id).find(|id| !kept.contains(id));
    Ok(one.ok_or("a merged segment")?)
}

struct Yard {
    kit: Kit,
    encoder: Arc<dyn Encoder>,
}

fn yard() -> Result<Yard, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["automobile", "car"]])));
    for number in 0..SHEETS {
        kit.tree.put(&format!("a{number}.md"), &sheet(&format!("a{number}x"), SHEET_ROWS));
    }
    kit.tree.put("car.md", &planted("first", 1));
    synced_whole(&kit)?;
    for number in 0..SHEETS {
        kit.tree.put(&format!("b{number}.md"), &sheet(&format!("b{number}x"), SHEET_ROWS));
    }
    kit.tree.put("wheels.md", &planted("second", 2));
    kit.tree.put("other.md", &planted("hidden", 3));
    synced_whole(&kit)?;
    encode(&kit, &encoder, Duration::from_secs(60))?;
    file_by_cluster(&kit, Allowance::default())?;
    kit.tree.put("fresh.md", &planted("third", 4));
    synced_whole(&kit)?;
    encode(&kit, &encoder, Duration::from_secs(60))?;
    Ok(Yard { kit, encoder })
}

struct Cars {
    best: Vec<String>,
    hidden: usize,
}

fn cars(yard: &Yard, filter: Option<&str>, most: usize) -> Result<Cars, Box<dyn std::error::Error>> {
    let request = Request { filter: filter.map(str::to_owned), ..Request::one("automobile", 100_000) };
    let learned = Learned { meaning: Offer::Ready(Arc::clone(&yard.encoder)), ranking: Offer::Off };
    let answer = search(&yard.kit.pool, &yard.kit.scopes(), &request, &learned)?;
    let hidden = answer.hits.iter().filter(|hit| hit.at == HIDDEN).count();
    let mut best: Vec<String> = answer.hits.into_iter().take(most).map(|hit| hit.at).collect();
    best.sort_unstable();
    Ok(Cars { best, hidden })
}

#[test]
fn a_passage_of_a_segment_stored_by_cluster_is_found_first_by_its_meaning() -> Tested {
    let kit = Kit::new()?;
    let sections: Vec<String> = (0..400).map(|number| format!("# s{number}\n\nword{number}\n\n")).collect();
    kit.tree.put("big.md", &sections.concat());
    kit.sync()?;
    kit.tree.put("car.md", "# car\n\ncar\n");
    kit.sync()?;
    merge_but(&kit, &[])?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["automobile", "car"]])));
    encode(&kit, &encoder, Duration::from_secs(60))?;
    file_by_cluster(&kit, Allowance::default())?;
    let snapshot = kit.collection.snapshot();
    let files = snapshot.parts().iter().flat_map(|part| part.vectors.iter());
    let shapes: Vec<(u32, bool)> =
        files.map(|file| (file.rows(), file.clustering() != Clustering::default())).collect();
    assert_eq!(shapes, [(401, true)]);
    let answer = meant(&kit, "automobile", 2_000, Some(&encoder))?;
    let first = answer.hits.first().map(|hit| hit.at.as_str());
    assert_eq!((first, answer.partial.as_deref()), (Some("kit/car.md:1-3"), None));
    Ok(())
}

#[test]
fn clustered_segments_and_a_plain_one_answer_one_search_together() -> Tested {
    let yard = yard()?;
    let snapshot = yard.kit.collection.snapshot();
    let files = snapshot.parts().iter().flat_map(|part| part.vectors.iter());
    let shapes: Vec<(u32, bool)> =
        files.map(|file| (file.rows(), file.clustering() != Clustering::default())).collect();
    assert_eq!(shapes, [(1_679, true), (1_681, true), (2, false)]);
    let found = cars(&yard, None, 4)?;
    assert_eq!((found.best, found.hidden), (PLANTED.map(str::to_owned).to_vec(), 1));
    Ok(())
}

#[test]
fn a_filter_that_bars_rows_of_a_clustered_segment_keeps_them_out_of_the_probe() -> Tested {
    let yard = yard()?;
    let found = cars(&yard, Some("type != hidden"), 3)?;
    let expected = ["kit/car.md:4-6", "kit/fresh.md:4-6", "kit/wheels.md:4-6"];
    assert_eq!((found.best, found.hidden), (expected.map(str::to_owned).to_vec(), 0));
    Ok(())
}

#[test]
fn a_filter_that_few_rows_pass_scores_each_of_them_exactly() -> Tested {
    let yard = yard()?;
    let found = cars(&yard, Some("type = first"), 100)?;
    assert_eq!((found.best, found.hidden), (vec!["kit/car.md:1-6".to_owned()], 0));
    Ok(())
}

#[test]
fn a_question_over_clustered_files_is_cut_into_lots_that_each_read_once() -> Tested {
    let yard = yard()?;
    let faults = &yard.kit.files.faults;
    cars(&yard, None, 4)?;
    let before = faults.reads();
    cars(&yard, None, 4)?;
    let (clustered, members_and_signs) = (2, 2);
    let rescored = 3_200_u64.div_ceil(64) + 1;
    assert_eq!(faults.reads() - before, clustered * members_and_signs + rescored);
    Ok(())
}

const SMALL_CELLS: Allowance = Allowance { sample_rows: 1_000, cell_rows: 16, run_rows: 1_000, shared_bytes: 64 << 20 };
const TWINS: [[&str; 2]; 8] = [
    ["automobile", "car"],
    ["blossom", "flower"],
    ["boulder", "rock"],
    ["brook", "stream"],
    ["feline", "cat"],
    ["infant", "baby"],
    ["physician", "doctor"],
    ["vessel", "ship"],
];

#[test]
fn every_meaning_is_found_in_a_file_whose_clusters_fill_several_lots() -> Tested {
    let kit = Kit::new()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&TWINS)));
    for number in 0..27 {
        kit.tree.put(&format!("a{number}.md"), &sheet(&format!("a{number}x"), SHEET_ROWS));
    }
    for [_, named] in TWINS {
        kit.tree.put(&format!("{named}.md"), &format!("# {named}\n\n{named}\n"));
    }
    synced_whole(&kit)?;
    encode(&kit, &encoder, Duration::from_secs(60))?;
    file_by_cluster(&kit, SMALL_CELLS)?;
    let snapshot = kit.collection.snapshot();
    let files = snapshot.parts().iter().flat_map(|part| part.vectors.iter());
    let lots: Vec<u32> = files.map(|file| file.clustering().clusters.div_ceil(128)).collect();
    assert_eq!(lots, [2]);
    for [asked, named] in TWINS {
        let answer = meant(&kit, asked, 2_000, Some(&encoder))?;
        let first = answer.hits.first().map(|hit| hit.at.clone());
        assert_eq!((first, answer.partial), (Some(format!("kit/{named}.md:1-3")), None), "{asked}");
    }
    Ok(())
}

fn kept(
    kit: &Kit,
    encoder: &Arc<dyn Encoder>,
    dimensions: Option<u32>,
) -> Result<Vec<u32>, Box<dyn std::error::Error>> {
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows: 100,
        segment_bytes: u64::MAX,
        every: Duration::from_secs(60),
        rooms: [2, 1, 1, 1, 1, 1],
        source: "tree".to_owned(),
        converter: None,
        encoder: Some(at_hand(Arc::clone(encoder))),
        dimensions,
        readers: None,
        left_out: sift_sync::LeftOutPassages::Stay,
    };
    let source: Arc<dyn Source> = Arc::<sift_testkit::tree::Tree>::clone(&kit.tree);
    sync(&kit.pool, &kit.collection, source, plan)?;
    let snapshot = kit.collection.snapshot();
    Ok(snapshot.parts().iter().flat_map(|part| part.vectors.iter()).map(|file| file.width()).collect())
}

#[test]
fn a_collection_that_keeps_half_the_dimensions_is_ranked_on_one_scale_with_one_that_keeps_all() -> Tested {
    let (half, whole) = (Kit::new()?, Kit::new()?);
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["automobile", "car"]])));
    half.tree.put("exact.md", "# car\n\ncar\n");
    whole.tree.put("near.md", "# car\n\ncar car wheel\n");
    whole.tree.put("far.md", "# wheel\n\nroad engine\n");
    assert_eq!((kept(&half, &encoder, Some(64))?, kept(&whole, &encoder, None)?), (vec![64], vec![128]));
    let scopes = [
        Scope { name: "half".to_owned(), collection: Arc::clone(&half.collection) },
        Scope { name: "whole".to_owned(), collection: Arc::clone(&whole.collection) },
    ];
    let learned = Learned { meaning: Offer::Ready(Arc::clone(&encoder)), ranking: Offer::Off };
    let answer = search(&half.pool, &scopes, &Request::one("automobile", 2_000), &learned)?;
    let found: Vec<&str> = answer.hits.iter().map(|hit| hit.at.as_str()).collect();
    assert_eq!(
        (found, answer.partial.as_deref()),
        (vec!["half/exact.md:1-3", "whole/near.md:1-3", "whole/far.md:1-3"], None)
    );
    Ok(())
}
