use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::looping::unlooped;
use sift_core::page::{DecoderTask, PageEnd};
use sift_core::time::{Clock, Deadline};
use sift_infer::batching::ReaderBatching;
use sift_infer::describer::describing_reader;
use sift_infer::patches::Raster;
use sift_infer::prompting::{MOST_ROWS_WRITING, ReadingAsk};
use sift_infer::regions::{RegionAsked, RegionReader, seats_of};
use sift_infer::work::desk::{DecoderDesk, MOST_POOLED};
use sift_model::describing_package::DescribingPackage;
use sift_model::package::Device;
use sift_model::reading_package::ReadingPackage;
use sift_model::unfit::Unfit;
use sift_proto::calls::{AnswerWork, CallWork, CropAsked, ModelAnswer};
use sift_proto::page::Picture;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_store::disk::Disk;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::runtime::shared;
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::describing_model::{describer_bench, opened_describer};
use crate::reading_decoder::{Bench, bench, opened_reader};
use crate::talk::{HELD, Talk, graph_form, greeted};

const MOST_TURNS: usize = 64;
const FEW_WORDS: usize = 8;
const PUT_OUT: &str = "the model was put out before the crop was read";
const ONE_CROP: &str = "a decoder takes one crop a call";
const UNFIT: &str = "the decoder does not take a crop of that size";

pub(crate) fn crop(seed: u64, [wide, tall]: [u32; 2]) -> Result<Picture, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(seed);
    let count = wide.saturating_mul(tall).saturating_mul(3);
    let pixels = (0..count).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect();
    Ok(Picture::new(wide, tall, pixels)?)
}

fn crops() -> Result<Vec<Picture>, Box<dyn std::error::Error>> {
    [[24, 24], [48, 16], [32, 40]].into_iter().zip(3_u64..).map(|(sides, seed)| crop(seed, sides)).collect()
}

fn alone(reader: &mut RegionReader, picture: &Picture, ask: ReadingAsk) -> Result<String, Box<dyn std::error::Error>> {
    let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
    let raster = Raster { height, width, pixels: picture.pixels() };
    let read = reader.read(&[RegionAsked { raster, ask }])?.into_iter().next().ok_or("a text")?;
    Ok(unlooped(&read).map_or_else(|| read.clone(), str::to_owned))
}

fn cut_short(recipe: &str) -> Result<String, Box<dyn std::error::Error>> {
    let (before, rest) = recipe.split_once("\"most_words\":").ok_or("most_words")?;
    let after = rest.trim_start_matches(|letter: char| letter.is_ascii_digit() || letter == ' ');
    Ok(format!("{before}\"most_words\":{FEW_WORDS}{after}"))
}

pub(crate) fn brief(
    folder: &Path,
    identity: fn(&dyn Files, &Path, Deadline) -> Result<ContentHash, Unfit>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = folder.join("package.json");
    fs::write(&path, cut_short(&fs::read_to_string(&path)?)?)?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let renamed = folder.with_file_name(identity(&Disk::from(clock), folder, deadline)?.to_string());
    fs::rename(folder, &renamed)?;
    Ok(renamed)
}

struct Briefed {
    folder: PathBuf,
    reader: RegionReader,
    _bench: Bench,
}

fn briefed() -> Result<Briefed, Box<dyn std::error::Error>> {
    let bench = bench()?;
    let folder = brief(&bench.folder(), ReadingPackage::identity)?;
    let package = opened_reader(&folder)?;
    let reader = RegionReader::of(shared()?, &package, Device::Cpu, ReaderBatching::whole(8))?;
    let reader = reader.checked(package.reference())?.bounded(FEW_WORDS);
    Ok(Briefed { folder, reader, _bench: bench })
}

fn read_call(task: DecoderTask, picture: Picture) -> CallWork {
    CallWork::Read { crops: vec![CropAsked { task, picture }] }
}

fn loaded(kind: ModelKind, folder: &Path, seats: u32) -> Result<Talk, Box<dyn std::error::Error>> {
    let mut talk = greeted()?;
    let answered = talk.asked(&crate::talk::loading(HELD, kind, folder, graph_form(), seats))?;
    let WorkerNews::Loaded { .. } = answered else { return Err(format!("not loaded: {answered:?}").into()) };
    Ok(talk)
}

fn written(answer: ModelAnswer) -> Result<(u64, String), Box<dyn std::error::Error>> {
    let AnswerWork::Written { texts } = answer.work else { return Err("texts".into()) };
    let [text] = texts.as_slice() else { return Err("one text a crop".into()) };
    Ok((answer.id, text.text.clone()))
}

fn turned(talk: &mut Talk, read: &mut BTreeMap<u64, String>) -> Result<bool, Box<dyn std::error::Error>> {
    talk.tell(&WorkerOrder::Turn { model: HELD })?;
    loop {
        let said = talk.hear()?;
        if let WorkerNews::Turned { model: HELD, waits, .. } = said {
            return Ok(waits);
        }
        let WorkerNews::Answer(answer) = said else { return Err(format!("unexpected: {said:?}").into()) };
        let (id, text) = written(answer)?;
        if read.insert(id, text).is_some() {
            return Err(format!("crop {id} was answered twice").into());
        }
    }
}

fn turned_until_done(talk: &mut Talk) -> Result<BTreeMap<u64, String>, Box<dyn std::error::Error>> {
    let mut read = BTreeMap::new();
    for _ in 0..MOST_TURNS {
        if !turned(talk, &mut read)? {
            return Ok(read);
        }
    }
    Err("the crops were never all read".into())
}

fn assert_read_as_alone(kind: ModelKind, folder: &Path, mut reference: RegionReader, seats: u32) -> Tested {
    let mut talk = loaded(kind, folder, seats)?;
    let asked = crops()?;
    let work = |picture: &Picture| {
        if kind == ModelKind::Describing {
            CallWork::Describe { crops: vec![picture.clone()] }
        } else {
            read_call(DecoderTask::Text, picture.clone())
        }
    };
    let first = asked.first().ok_or("a crop")?;
    assert_eq!(talk.call(1, HELD, work(first))?, WorkerNews::Waits { model: HELD });
    for (id, picture) in (2_u64..).zip(asked.iter().skip(1)) {
        talk.tell(&crate::talk::called(id, HELD, work(picture)))?;
    }
    let read = turned_until_done(&mut talk)?;
    let mut wanted = BTreeMap::new();
    for (id, picture) in (1_u64..).zip(&asked) {
        wanted.insert(id, alone(&mut reference, picture, ReadingAsk::Text)?);
    }
    assert_eq!(read, wanted);
    Ok(())
}

#[test]
fn a_reader_built_for_engines_seats_their_rows_and_one_over_whole_graphs_seats_what_is_asked() {
    let whole = ReaderBatching::whole(16);
    let engines = ReaderBatching { rows: 16, prompt_rows: 8, ..whole };
    let widest = ReaderBatching { rows: MOST_ROWS_WRITING.saturating_sub(1), ..whole };
    assert_eq!([engines.at_once(8), engines.at_once(1), engines.at_once(40)], [16, 16, 16]);
    assert_eq!([whole.at_once(8), whole.at_once(1), whole.at_once(40)], [8, 1, 40]);
    assert_eq!(widest.at_once(8), 255);
}

#[test]
fn a_loaded_reader_seats_by_the_batching_it_was_opened_with() -> Tested {
    let bench = bench()?;
    let package = opened_reader(&bench.folder())?;
    let narrow = ReaderBatching { rows: 2, ..ReaderBatching::whole(8) };
    let two = RegionReader::of(shared()?, &package, Device::Cpu, narrow)?;
    let any = RegionReader::of(shared()?, &package, Device::Cpu, ReaderBatching::whole(8))?;
    assert_eq!([seats_of(&two, 8), seats_of(&any, 8)], [2, 8]);
    Ok(())
}

#[test]
fn crops_read_by_turns_on_one_seat_come_back_as_read_alone() -> Tested {
    let held = briefed()?;
    assert_read_as_alone(ModelKind::Reading, &held.folder, held.reader, 1)
}

#[test]
fn crops_read_side_by_side_come_back_as_read_alone() -> Tested {
    let held = briefed()?;
    assert_read_as_alone(ModelKind::Reading, &held.folder, held.reader, 3)
}

#[test]
fn pictures_described_by_turns_come_back_as_described_alone() -> Tested {
    let bench = describer_bench()?;
    let folder = brief(&bench.folder(), DescribingPackage::identity)?;
    let package = opened_describer(&folder)?;
    let reader = describing_reader(shared()?, &package, Device::Cpu, ReaderBatching::whole(8))?;
    assert_read_as_alone(ModelKind::Describing, &folder, reader.checked(package.reference())?, 2)
}

#[test]
fn a_turn_with_nothing_to_read_ends_with_nobody_waiting() -> Tested {
    let bench = bench()?;
    let mut talk = loaded(ModelKind::Reading, &bench.folder(), 2)?;
    let turned = talk.asked(&WorkerOrder::Turn { model: HELD })?;
    assert!(matches!(turned, WorkerNews::Turned { model: HELD, waits: false, .. }), "{turned:?}");
    Ok(())
}

#[test]
fn a_call_of_other_than_one_crop_or_of_a_crop_the_decoder_does_not_take_is_refused() -> Tested {
    let bench = bench()?;
    let mut talk = loaded(ModelKind::Reading, &bench.folder(), 2)?;
    let picture = crop(1, [24, 24])?;
    let both = vec![CropAsked { task: DecoderTask::Text, picture }; 2];
    let refused = |call, reason: &str| WorkerNews::Refused { call, reason: reason.to_owned() };
    assert_eq!(talk.call(1, HELD, CallWork::Read { crops: both })?, refused(1, ONE_CROP));
    assert_eq!(talk.call(2, HELD, CallWork::Read { crops: Vec::new() })?, refused(2, ONE_CROP));
    assert_eq!(talk.call(3, HELD, CallWork::Describe { crops: Vec::new() })?, refused(3, ONE_CROP));
    let strip = crop(2, [4096, 4])?;
    assert_eq!(talk.call(4, HELD, read_call(DecoderTask::Text, strip))?, refused(4, UNFIT));
    let rows = vec![vec![1]];
    let not_rows = talk.call(5, HELD, CallWork::Encode { rows })?;
    assert_eq!(not_rows, refused(5, "the worker does not hold that model"));
    Ok(())
}

#[test]
fn crops_that_a_decoder_holds_are_refused_when_it_is_unloaded() -> Tested {
    let bench = bench()?;
    let mut talk = loaded(ModelKind::Reading, &bench.folder(), 1)?;
    let picture = crop(1, [24, 24])?;
    assert_eq!(talk.call(1, HELD, read_call(DecoderTask::Table, picture.clone()))?, WorkerNews::Waits { model: HELD });
    talk.tell(&crate::talk::called(2, HELD, read_call(DecoderTask::Formula, picture)))?;
    talk.tell(&WorkerOrder::Unload { model: HELD })?;
    let refused = |call| WorkerNews::Refused { call, reason: PUT_OUT.to_owned() };
    assert_eq!(
        [talk.hear()?, talk.hear()?, talk.hear()?],
        [refused(1), refused(2), WorkerNews::Unloaded { model: HELD }]
    );
    Ok(())
}

#[test]
fn a_desk_keeps_the_calls_it_was_given_and_lets_go_of_one_that_is_withdrawn() -> Tested {
    let held = briefed()?;
    let mut desk = DecoderDesk::new(held.reader, 2);
    assert_eq!((desk.waits(), desk.held()), (false, Vec::new()));
    let asked = CropAsked { task: DecoderTask::Text, picture: crop(1, [24, 24])? };
    assert!(desk.takes(&asked));
    assert!(!desk.takes(&CropAsked { task: DecoderTask::Text, picture: crop(1, [4096, 4])? }));
    for call in 1..=3 {
        desk.admit(call, asked.clone());
    }
    desk.withdraw(2);
    assert_eq!((desk.waits(), desk.held()), (true, vec![1, 3]));
    let mut read = Vec::new();
    for _ in 0..MOST_TURNS {
        read.extend(desk.turn()?.into_iter().map(|done| done.call));
        if !desk.waits() {
            break;
        }
    }
    read.sort_unstable();
    assert_eq!((read, desk.held()), (vec![1, 3], Vec::new()));
    Ok(())
}

#[test]
fn a_desk_pools_no_more_crops_than_its_bound() -> Tested {
    let held = briefed()?;
    let mut desk = DecoderDesk::new(held.reader, 1);
    let asked = CropAsked { task: DecoderTask::Text, picture: crop(1, [24, 24])? };
    for call in 0..u64::try_from(MOST_POOLED)? {
        assert!(desk.takes(&asked), "crop {call}");
        desk.admit(call, asked.clone());
    }
    assert!(!desk.takes(&asked));
    Ok(())
}

fn finished(desk: &mut DecoderDesk) -> Result<Vec<(PageEnd, String)>, Box<dyn std::error::Error>> {
    let mut read = Vec::new();
    for _ in 0..MOST_TURNS {
        read.extend(desk.turn()?.into_iter().map(|done| (done.text.end, done.text.text)));
        if !desk.waits() {
            return Ok(read);
        }
    }
    Err("never done".into())
}

#[test]
fn a_text_that_reaches_the_most_words_ends_at_the_bound() -> Tested {
    let held = briefed()?;
    let reader = held.reader.bounded(1);
    let mut desk = DecoderDesk::new(reader, 1);
    desk.admit(1, CropAsked { task: DecoderTask::Text, picture: crop(1, [24, 24])? });
    let ends: Vec<PageEnd> = finished(&mut desk)?.into_iter().map(|(end, _)| end).collect();
    assert_eq!(ends, [PageEnd::AtBound]);
    Ok(())
}

#[test]
fn a_crop_is_read_with_the_prompt_of_its_task() -> Tested {
    let (held, mut other) = (briefed()?, briefed()?);
    let picture = crop(1, [24, 24])?;
    let tasks = [
        (DecoderTask::Text, ReadingAsk::Text),
        (DecoderTask::Table, ReadingAsk::Table),
        (DecoderTask::Formula, ReadingAsk::Formula),
        (DecoderTask::Chart, ReadingAsk::Chart),
    ];
    let mut desk = DecoderDesk::new(held.reader, 1);
    let mut wanted = BTreeMap::new();
    for (call, (task, ask)) in (1_u64..).zip(tasks) {
        desk.admit(call, CropAsked { task, picture: picture.clone() });
        wanted.insert(call, alone(&mut other.reader, &picture, ask)?);
    }
    let mut read = BTreeMap::new();
    for _ in 0..MOST_TURNS {
        read.extend(desk.turn()?.into_iter().map(|done| (done.call, done.text.text)));
        if !desk.waits() {
            break;
        }
    }
    let distinct: BTreeSet<&String> = wanted.values().collect();
    assert_eq!((distinct.len(), read), (tasks.len(), wanted));
    Ok(())
}
