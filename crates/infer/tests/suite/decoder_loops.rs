use sift_core::looping::unlooped;
use sift_core::page::{DecoderTask, PageEnd};
use sift_infer::batching::ReaderBatching;
use sift_infer::patches::Raster;
use sift_infer::prompting::ReadingAsk;
use sift_infer::reader_files::processor_files;
use sift_infer::regions::{RegionAsked, RegionReader, reading_parts, seated};
use sift_infer::work::desk::DecoderDesk;
use sift_model::package::Device;
use sift_model::tokens::Tokens;
use sift_proto::calls::CropAsked;
use sift_proto::page::Picture;
use sift_testkit::runtime::shared;
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::reading_decoder::{Bench, bench};

const COMES_AGAIN: &str = "again and again ";
const COPIES: usize = 300;
const WORDS: usize = 6;
const MOST_TURNS: usize = 64;

fn repeating(bench: &Bench, word: &str, room: usize) -> Result<RegionReader, Box<dyn std::error::Error>> {
    let package = &bench.package;
    let told = String::from_utf8_lossy(package.tokenizer()).into_owned();
    let looping = format!("\"{}\":", COMES_AGAIN.repeat(COPIES));
    let mut parts = reading_parts(package, ReaderBatching { room, ..ReaderBatching::whole(8) })?;
    parts.tokens =
        Tokens::load(told.replace(&format!("\"{word}\":"), &looping).as_bytes(), package.recipe().most_words)?;
    Ok(seated(shared()?, &processor_files(&package.files(Device::Cpu)), parts)?.bounded(WORDS))
}

fn crop(seed: u64) -> Result<Picture, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(seed);
    let pixels = (0..24 * 24 * 3).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect();
    Ok(Picture::new(24, 24, pixels)?)
}

type Texts = Vec<(u64, PageEnd, String)>;

fn desk_read(reader: RegionReader, seeds: &[u64]) -> Result<Texts, Box<dyn std::error::Error>> {
    let mut desk = DecoderDesk::new(reader, 2);
    for seed in seeds {
        desk.admit(*seed, CropAsked { task: DecoderTask::Text, picture: crop(*seed)? });
    }
    let mut read = Vec::new();
    for _ in 0..MOST_TURNS {
        read.extend(desk.turn()?.into_iter().map(|done| (done.call, done.text.end, done.text.text)));
        if !desk.waits() {
            read.sort_by_key(|(call, ..)| *call);
            return Ok(read);
        }
    }
    Err("never done".into())
}

fn expected(reader: &mut RegionReader, seed: u64) -> Result<(u64, PageEnd, String), Box<dyn std::error::Error>> {
    let picture = crop(seed)?;
    let raster = Raster { height: 24, width: 24, pixels: picture.pixels() };
    let raw = reader.read(&[RegionAsked { raster, ask: ReadingAsk::Text }])?.into_iter().next().ok_or("a text")?;
    let looped = unlooped(&raw).map(str::to_owned);
    Ok(looped.map_or((seed, PageEnd::AtBound, raw), |kept| (seed, PageEnd::InLoop, kept)))
}

#[test]
fn a_text_that_repeats_itself_is_kept_once_and_the_texts_beside_it_whole() -> Tested {
    let bench = bench()?;
    let seeds = [1, 2, 3, 4, 5, 6, 7, 8];
    let plain = desk_read(
        RegionReader::of(shared()?, &bench.package, Device::Cpu, ReaderBatching::whole(8))?.bounded(WORDS),
        &seeds,
    )?;
    let last: Vec<&str> = plain.iter().filter_map(|(_, _, text)| text.split_whitespace().last()).collect();
    let word = last.first().copied().ok_or("a text that was read")?;
    let written = desk_read(repeating(&bench, word, 8)?, &seeds)?;
    let mut alone = repeating(&bench, word, 8)?;
    let wanted = seeds.iter().map(|seed| expected(&mut alone, *seed)).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(written, wanted);
    let looped = written.iter().filter(|(_, end, _)| *end == PageEnd::InLoop).count();
    assert!(looped > 0 && looped < seeds.len(), "{looped} of {} texts repeat themselves", seeds.len());
    Ok(())
}

fn ending_at_a_word_it_writes(bench: &Bench) -> Result<RegionReader, Box<dyn std::error::Error>> {
    let package = &bench.package;
    let mut plain = RegionReader::of(shared()?, package, Device::Cpu, ReaderBatching::whole(8))?.bounded(WORDS);
    let picture = crop(1)?;
    let raster = Raster { height: 24, width: 24, pixels: picture.pixels() };
    let words = plain.words(&[RegionAsked { raster, ask: ReadingAsk::Text }])?;
    let written = words.first().and_then(|words| words.get(1)).copied().ok_or("a second word")?;
    let told = String::from_utf8_lossy(package.tokenizer()).into_owned();
    let swapped = told
        .replace("\"</s>\": 2", "\"spare\": 2")
        .replace(&format!("\"word{written}\": {written}"), &format!("\"</s>\": {written}"))
        .replace("\"id\": 2, \"content\": \"</s>\"", &format!("\"id\": {written}, \"content\": \"</s>\""));
    let mut parts = reading_parts(package, ReaderBatching::whole(8))?;
    parts.tokens = Tokens::load(swapped.as_bytes(), package.recipe().most_words)?;
    Ok(seated(shared()?, &processor_files(&package.files(Device::Cpu)), parts)?.bounded(WORDS))
}

#[test]
fn a_text_that_ends_before_the_bound_ends_whole() -> Tested {
    let bench = bench()?;
    let read = desk_read(ending_at_a_word_it_writes(&bench)?, &[1])?;
    assert_eq!(read, [(1, PageEnd::Whole, "Assistant".to_owned())]);
    Ok(())
}

fn turns_to_read(reader: RegionReader, seed: u64) -> Result<(usize, PageEnd), Box<dyn std::error::Error>> {
    let mut desk = DecoderDesk::new(reader, 1);
    desk.admit(seed, CropAsked { task: DecoderTask::Text, picture: crop(seed)? });
    for turn in 1..=MOST_TURNS {
        if let Some(done) = desk.turn()?.into_iter().next() {
            return Ok((turn, done.text.end));
        }
    }
    Err("never done".into())
}

#[test]
fn a_text_that_goes_on_repeating_itself_is_ended_before_its_bound_and_any_other_is_not() -> Tested {
    let bench = bench()?;
    let one_word = || ReaderBatching { room: 1, ..ReaderBatching::whole(1) };
    let seeds = [1, 2, 3, 4, 5, 6, 7, 8];
    let plain = || -> Result<RegionReader, Box<dyn std::error::Error>> {
        Ok(RegionReader::of(shared()?, &bench.package, Device::Cpu, one_word())?.bounded(WORDS))
    };
    let read = desk_read(plain()?, &seeds)?;
    let word = read.iter().find_map(|(_, _, text)| text.split_whitespace().last()).ok_or("a text that was read")?;
    let (mut ended_early, mut whole) = (0, 0);
    for seed in seeds {
        let (usual, _) = turns_to_read(plain()?, seed)?;
        let (turns, end) = turns_to_read(repeating(&bench, word, 1)?, seed)?;
        if end == PageEnd::InLoop {
            assert!(turns <= usual, "seed {seed}: {turns} turns, and {usual} without the repetition");
            ended_early += usize::from(turns < usual);
        } else {
            whole += usize::from(turns == usual);
        }
    }
    assert!(ended_early > 0 && whole > 0, "{ended_early} ended early, {whole} read to their end");
    Ok(())
}
