use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::hash::ContentHash;
use sift_core::held::Asker;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_encode::{Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkerFault, vectors};
use sift_index::collection::{Collection, forsaken};
use sift_index::scan::covered;
use sift_index::vectors::{Extent, bits, code};
use sift_store::failure::Failure;
use sift_store::manifest::vector_name;
use sift_sync::lent::{CalledBack, Lent};
use sift_sync::merge::{due_join, merges};
use sift_sync::report::RecallCause;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::{Heard, Plan, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;
use sift_testkit::tree::Tree;

use crate::observed::{EVERY, Observed, Published, wait};
use crate::rig::{attach, craft};
use crate::support::{plan, put, segments, tag};

type Tested = Result<(), Box<dyn std::error::Error>>;

const ROWS: usize = 2_048;
const ROUNDS: u64 = 2;
const RECALLED_FROM: u64 = 8;
const RECALLED: &str = "the model is needed elsewhere";
const MOST_FILES: usize = 24;
const SEEDS: u64 = 6;
const MOST_LOSSES: u64 = 12;

struct Paced {
    inner: Arc<Fake>,
    collection: Arc<Collection>,
    published: Arc<Published>,
    rounds: Arc<AtomicU64>,
}

impl ModelSeam for Paced {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        self.inner.standing()
    }
}

impl Encoder for Paced {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let seen = self.rounds.load(Ordering::SeqCst).saturating_add(ROUNDS);
        wait(&self.published, || {
            self.rounds.load(Ordering::SeqCst) >= seen && due_join(&self.collection.snapshot(), &|_| false).is_none()
        });
        self.inner.submit(rows, urgency)
    }
}

pub(crate) fn assert_whole(kit: &Kit) -> Tested {
    for part in kit.collection.snapshot().parts() {
        assert_eq!(part.vectors.len(), 1, "segment {}", part.opened.id);
    }
    assert_vectors(kit)
}

pub(crate) fn assert_vectors(kit: &Kit) -> Tested {
    let (io, snapshot, plain) = (kit.collection.bulk(), kit.collection.snapshot(), Fake::new("m"));
    for part in snapshot.parts() {
        let mut next = 0;
        for file in &part.vectors {
            assert_eq!(file.first(), next, "segment {}", part.opened.id);
            next = file.first().saturating_add(file.rows());
            let passages = part.opened.passages(io, &part.opened.rows.spans(io, file.first()..next)?)?;
            let ids =
                passages.iter().map(|text| plain.tokens(text, TextRole::Passage)).collect::<Result<Vec<_>, _>>()?;
            let own = vectors(&plain, ids, Urgency::Bulk, &Asker::default())?.into_iter().zip(&passages);
            let own: Vec<Vec<f32>> = own
                .map(|(vector, text)| if text.contains("void") { vec![0.0; vector.len()] } else { vector })
                .collect();
            let own: Vec<Vec<i8>> = own.iter().map(|vector| code(vector)).collect();
            let signs = own.iter().flat_map(|code| bits(&code.iter().copied().map(f32::from).collect::<Vec<f32>>()));
            let signs: Vec<u8> = signs.collect();
            let codes: Vec<u8> = own.concat().into_iter().map(i8::cast_unsigned).collect();
            assert_eq!((file.codes(io, 0..file.rows())?, file.bits(io, 0..file.rows())?), (codes, signs));
        }
        assert_eq!(next, part.opened.rows.count(), "segment {}", part.opened.id);
    }
    Ok(())
}

#[test]
fn a_segment_holds_few_vector_files_while_it_is_with_the_model() -> Tested {
    let observed = Observed::new()?;
    put(&observed.kit, 0, ROWS);
    let rounds = Arc::new(AtomicU64::default());
    let encoder = Arc::new(Paced {
        inner: Arc::new(Fake::new("m")),
        collection: Arc::clone(&observed.kit.collection),
        published: Arc::clone(&observed.published),
        rounds: Arc::clone(&rounds),
    });
    let hear = |heard: Heard| {
        rounds.fetch_add(u64::from(matches!(heard, Heard::Stages(_))), Ordering::SeqCst);
    };
    let report = observed.synced(ROWS, encoder, &hear)?;
    assert_eq!((report.encoded, report.meaning, segments(&observed.kit)), (wide(ROWS), None, 1));
    assert_eq!(observed.published.overdue.load(Ordering::SeqCst), 0);
    let named = locked(&observed.published.named);
    assert_eq!(named.faults, Vec::<String>::new());
    assert!(named.most <= MOST_FILES, "{}", named.most);
    drop(named);
    assert_whole(&observed.kit)
}

struct Losing {
    random: Seeded,
    left: u64,
}

fn lose_a_file(observed: &Observed, drawn: u64) -> bool {
    let collection = &observed.kit.collection;
    let snapshot = collection.snapshot();
    let files = snapshot
        .manifest()
        .segments
        .iter()
        .flat_map(|segment| segment.parts.iter().map(|file| vector_name(segment.id, file.id)));
    let Some(name) = files.max_by_key(|name| ContentHash::of(format!("{drawn}{name}").as_bytes())) else {
        return false;
    };
    let lost = collection.folder().join(name);
    observed.kit.files.faults.damage(&lost, 30);
    forsaken(collection, &Failure::Damaged(lost), collection.working().deadline)
}

fn change_the_folder(kit: &Kit, random: &mut Seeded, from: usize) -> Result<usize, Box<dyn std::error::Error>> {
    let next = from.saturating_add(usize::try_from(random.below(250))?).saturating_add(1);
    put(kit, from, next.saturating_sub(from));
    kit.tree.put(&format!("void/{from}.txt"), &format!("void {} cargo", tag(from)));
    for _ in 0..random.below(40) {
        kit.tree.remove(&format!("docs/d{:03}.txt", random.below(wide(next))));
    }
    Ok(next)
}

fn blanking() -> Arc<Fake> {
    Arc::new(Fake::with("m", Manner { numberless: Some("void".to_owned()), ..Manner::default() }))
}

#[test]
fn every_manifest_is_sound_while_files_are_attached_joined_merged_and_given_up_at_once() -> Tested {
    let given_up = AtomicU64::default();
    for seed in 0..SEEDS {
        let mut random = Seeded::new(seed);
        let observed = Observed::new()?;
        let losing = Mutex::new(Losing { random: Seeded::new(random.draw()), left: 0 });
        let hear = |heard: Heard| {
            let mut losing = locked(&losing);
            if matches!(heard, Heard::Stages(_)) && losing.left > 0 && losing.random.below(8) == 0 {
                let lost = u64::from(lose_a_file(&observed, losing.random.draw()));
                losing.left = losing.left.saturating_sub(lost);
                given_up.fetch_add(lost, Ordering::SeqCst);
            }
        };
        let mut from = 0;
        for rows in [90, 25, 400] {
            from = change_the_folder(&observed.kit, &mut random, from)?;
            locked(&losing).left = MOST_LOSSES;
            let amid_losses = observed.synced(rows, blanking(), &hear);
            let report = observed.synced(rows, blanking(), &|_| {})?;
            assert_eq!((report.meaning, report.failures), (None, 0), "seed {seed}: {amid_losses:?}");
            assert_eq!(locked(&observed.published.named).faults, Vec::<String>::new(), "seed {seed}");
            assert_whole(&observed.kit)?;
        }
    }
    assert!(given_up.into_inner() > 0);
    Ok(())
}

struct Late {
    tree: Arc<Tree>,
    published: Arc<Published>,
}

impl Source for Late {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == "late.txt" {
            wait(&self.published, || self.published.begun.load(Ordering::SeqCst) > 0);
        }
        self.tree.read(path, from, most)
    }
}

#[test]
fn the_last_words_are_searchable_while_vector_files_are_still_being_joined() -> Tested {
    let observed = Observed::new()?;
    let Observed { kit, published } = &observed;
    put(kit, 0, 30);
    kit.tree.put("late.txt", "the late ferry");
    published.stalled.store(true, Ordering::SeqCst);
    let source = Arc::new(Late { tree: Arc::clone(&kit.tree), published: Arc::clone(published) });
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Words(_)) {
            published.stalled.store(false, Ordering::SeqCst);
        }
    };
    let planned = Plan { encoder: Some(at_hand(Stepwise::over(&kit.collection))), ..plan(20, EVERY) };
    let report = watched(&kit.pool, &kit.collection, source, planned, &hear)?;
    assert_eq!((report.added, report.encoded, report.meaning), (31, 31, None));
    assert_eq!(published.overdue.load(Ordering::SeqCst), 0);
    assert_whole(kit)
}

struct Stepwise {
    inner: Fake,
    collection: Arc<Collection>,
    sent: AtomicU64,
}

impl Stepwise {
    fn over(collection: &Arc<Collection>) -> Arc<Self> {
        let inner = Fake::with("m", Manner { most_rows: Some(1), ..Manner::default() });
        Arc::new(Self { inner, collection: Arc::clone(collection), sent: AtomicU64::default() })
    }
}

impl ModelSeam for Stepwise {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        self.inner.standing()
    }
}

impl Encoder for Stepwise {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let pending = self.inner.submit(rows, urgency)?;
        let (before, collection) = (self.sent.fetch_add(1, Ordering::SeqCst), Arc::clone(&self.collection));
        Ok(Submitted::new(move || {
            until(|| encoded_rows(&collection) >= before);
            pending.finish()
        }))
    }
}

fn encoded_rows(collection: &Collection) -> u64 {
    collection.snapshot().parts().iter().map(|part| u64::from(covered(&part.vectors))).sum()
}

struct Recalling {
    encoder: Arc<dyn Encoder>,
    collection: Arc<Collection>,
    published: Arc<Published>,
    recalled: AtomicBool,
}

fn lent(recalling: &Arc<Recalling>) -> Lent<dyn Encoder> {
    let asked = Arc::clone(recalling);
    let recall = move || {
        let begun = asked.published.begun.load(Ordering::SeqCst) > 0;
        let recalled = begun && encoded_rows(&asked.collection) >= RECALLED_FROM;
        asked.recalled.fetch_or(recalled, Ordering::SeqCst);
        recalled.then(|| CalledBack { cause: RecallCause::Yielded, said: RECALLED.to_owned() })
    };
    Lent { model: Arc::clone(&recalling.encoder), recall: Arc::new(recall) }
}

#[test]
fn once_the_encoding_has_stopped_the_end_of_a_join_begins_no_further_fold() -> Tested {
    let observed = Observed::new()?;
    let Observed { kit, published } = &observed;
    put(kit, 0, 180);
    published.stalled.store(true, Ordering::SeqCst);
    let recalling = Arc::new(Recalling {
        encoder: Stepwise::over(&kit.collection),
        collection: Arc::clone(&kit.collection),
        published: Arc::clone(published),
        recalled: AtomicBool::default(),
    });
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Stages(_)) && recalling.recalled.load(Ordering::SeqCst) {
            published.stalled.store(false, Ordering::SeqCst);
        }
    };
    let planned = Plan { encoder: Some(lent(&recalling)), ..plan(20, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    assert_eq!((report.added, report.meaning.as_deref()), (180, Some(RECALLED)));
    assert_eq!((published.begun.load(Ordering::SeqCst), published.overdue.load(Ordering::SeqCst)), (1, 0));
    assert_eq!((segments(kit), merges(&kit.collection)?), (9, 2));
    Ok(())
}

pub(crate) fn craft_scattered(collection: &Arc<Collection>, from: usize) -> Result<(), Failure> {
    let id = craft(collection, &(from..).take(16).map(tag).collect::<Vec<String>>())?;
    (0..4).try_for_each(|first| attach(collection, id, Extent { first, rows: 1, width: 8 }))
}

fn assert_all_joined_while_the_model_rests(segments: usize) -> Tested {
    let observed = Observed::new()?;
    let Observed { kit, published } = &observed;
    (0..segments).try_for_each(|number| craft_scattered(&kit.collection, number.saturating_mul(16)))?;
    let wanted = wide(segments);
    published.stalled.store(true, Ordering::SeqCst);
    let fake = Arc::new(Fake::with("m", Manner { pausing_bulk_at: Some(0), ..Manner::default() }));
    let rounds = AtomicU64::default();
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Stages(_)) && rounds.fetch_add(1, Ordering::SeqCst) == 1 {
            published.stalled.store(false, Ordering::SeqCst);
            wait(published, || published.begun.load(Ordering::SeqCst) == wanted);
            fake.resume();
        }
    };
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    let planned = Plan { encoder: Some(at_hand(encoder)), dimensions: Some(8), ..plan(16, EVERY) };
    watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    assert_eq!(published.overdue.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn a_join_that_ends_begins_the_next_at_once_and_not_a_round_later() -> Tested {
    assert_all_joined_while_the_model_rests(3)
}

#[test]
fn files_are_joined_while_the_model_holds_more_segments_than_may_live() -> Tested {
    assert_all_joined_while_the_model_rests(65)
}

struct LateModel {
    fake: Arc<Fake>,
    published: Arc<Published>,
}

impl ModelSeam for LateModel {
    fn told(&self) -> ModelTold {
        self.fake.told()
    }

    fn standing(&self) -> ModelStanding {
        let standing = self.fake.standing();
        let roomy = self.published.begun.load(Ordering::SeqCst) > 0;
        ModelStanding { roomy, ..standing }
    }
}

impl Encoder for LateModel {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.fake.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        self.fake.submit(rows, urgency)
    }
}

#[test]
fn a_model_that_has_room_once_the_files_of_a_segment_are_joined_is_given_that_segment_at_once() -> Tested {
    let observed = Observed::new()?;
    let Observed { kit, published } = &observed;
    craft_scattered(&kit.collection, 0)?;
    published.stalled.store(true, Ordering::SeqCst);
    let fake = Arc::new(Fake::new("m"));
    let hear = |heard: Heard| {
        if matches!(heard, Heard::Stages(_)) && fake.encoded().rows > 0 {
            published.stalled.store(false, Ordering::SeqCst);
        }
    };
    let late: Arc<dyn Encoder> = Arc::new(LateModel { fake: Arc::clone(&fake), published: Arc::clone(published) });
    let planned = Plan { encoder: Some(at_hand(late)), dimensions: Some(8), ..plan(16, EVERY) };
    let report = watched(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), planned, &hear)?;
    assert_eq!((report.encoded, published.overdue.load(Ordering::SeqCst)), (12, 0));
    Ok(())
}
