use sift_infer::asking::PictureSizing;
use sift_infer::batching::ReaderBatching;
use sift_infer::fitting::{PixelBounds, fitted, resampled};
use sift_infer::hands::work_groups;
use sift_infer::patches::{PatchGrid, Raster};
use sift_infer::prompting::{
    MOST_ROWS_WRITING, MOST_WORDS_A_ROW, PromptBatch, ReaderPrompt, ReadingAsk, RowWritten, RowsWriting, end_token,
};
use sift_infer::regions::{ReaderSettings, ReadingSeats, RegionAsked, RegionReader};
use sift_infer::rounding::Shapes;
use sift_infer::session::Breakdown;
use sift_infer::session::decoding::ReaderFiles;
use sift_model::tokens::Tokens;
use sift_sched::pool::Lost;
use sift_testkit::recited::{PromptToken, TokenSight, recited};
use sift_testkit::sighted::{PictureGiven, sighted};
use sift_testkit::tiny_reader::{READER_HIDDEN, READER_LAYERS, SIGHT_MERGE, SIGHT_PATCH, SIGHT_SIDE, reader_tokenizer};

use crate::Tested;
use crate::reading_decoder::{Bench, bench, processor_files};

const PUBLISHED: PixelBounds = PixelBounds { least: 112_896, most: 1_003_520 };
const TINY: PixelBounds = PixelBounds { least: 16, most: 4096 };
const GRID: PatchGrid = PatchGrid { patch: SIGHT_PATCH, merge: SIGHT_MERGE, side: SIGHT_SIDE };
const MOST_WORDS: usize = 7;
const MOST_PROMPT: u32 = 4096;

fn pixels(height: usize, width: usize) -> Vec<u8> {
    let count = height.saturating_mul(width).saturating_mul(3);
    (0..count).map(|at| u8::try_from(at.saturating_mul(37).saturating_add(11) % 251).unwrap_or(0)).collect()
}

fn tokens() -> Result<Tokens, Box<dyn std::error::Error>> {
    Ok(Tokens::load(reader_tokenizer().as_bytes(), MOST_PROMPT)?)
}

#[test]
fn a_picture_is_brought_to_the_size_the_published_rule_gives() {
    let cases = [
        ([336, 336], Some([336, 336])),
        ([350, 406], Some([336, 392])),
        ([42, 5000], Some([56, 5012])),
        ([70, 2100], Some([56, 2100])),
        ([20, 900], Some([56, 2268])),
        ([900, 12], Some([2912, 56])),
        ([1200, 1600], Some([840, 1148])),
        ([3000, 2000], Some([1204, 812])),
        ([100, 100], Some([336, 336])),
        ([7, 1500], None),
        ([2200, 31], Some([2856, 56])),
        ([1004, 1000], Some([980, 980])),
        ([448, 252], Some([448, 252])),
        ([10, 10], Some([336, 336])),
        ([0, 10], None),
    ];
    for ([height, width], wanted) in cases {
        assert_eq!(fitted(height, width, 28, PUBLISHED), wanted, "{height} by {width}");
    }
    let small = [([8, 12], [8, 12]), ([5, 7], [4, 8]), ([9, 6], [8, 8]), ([3, 3], [4, 4]), ([100, 90], [64, 60])];
    for ([height, width], wanted) in small {
        assert_eq!(fitted(height, width, 4, TINY), Some(wanted), "{height} by {width}");
    }
    assert_eq!(fitted(2, 30, 4, TINY), Some([4, 60]));
    assert_eq!(fitted(8, 12, 0, TINY), None);
}

#[test]
fn a_picture_is_resampled_as_the_published_preprocessor_resamples_it() {
    let narrow: [u8; 96] = [
        64, 93, 130, 187, 74, 115, 141, 192, 79, 126, 164, 203, 71, 103, 140, 132, 86, 125, 160, 136, 93, 137, 177,
        149, 83, 121, 158, 61, 106, 143, 167, 66, 117, 153, 178, 79, 98, 136, 181, 78, 121, 161, 86, 87, 131, 163, 98,
        93, 114, 154, 156, 99, 137, 161, 52, 110, 151, 181, 65, 112, 129, 169, 91, 114, 152, 141, 77, 124, 169, 195,
        90, 127, 146, 113, 104, 131, 137, 103, 101, 145, 137, 125, 108, 150, 156, 69, 124, 141, 123, 78, 115, 158, 109,
        71, 118, 164,
    ];
    let given = pixels(5, 7);
    assert_eq!(resampled(&Raster { height: 5, width: 7, pixels: &given }, 8, 4), narrow);
    let halved: [u8; 54] = [
        84, 91, 131, 172, 102, 112, 125, 172, 92, 114, 151, 188, 67, 113, 150, 155, 75, 112, 134, 171, 91, 115, 152,
        161, 95, 132, 172, 74, 81, 121, 162, 92, 102, 115, 162, 82, 94, 141, 178, 164, 103, 140, 175, 65, 102, 124,
        161, 81, 105, 142, 151, 85, 122, 162,
    ];
    let square = pixels(6, 6);
    assert_eq!(resampled(&Raster { height: 6, width: 6, pixels: &square }, 6, 3), halved);
    assert_eq!(resampled(&Raster { height: 6, width: 6, pixels: &square }, 6, 6), square);
}

#[test]
fn a_picture_made_lower_and_wider_at_once_is_resampled_as_published() {
    let wanted: [u8; 144] = [
        94, 131, 170, 95, 134, 160, 95, 139, 135, 117, 131, 126, 158, 110, 135, 146, 100, 143, 81, 102, 148, 71, 124,
        139, 117, 165, 118, 142, 156, 110, 147, 99, 115, 149, 72, 118, 71, 113, 157, 79, 124, 144, 103, 149, 116, 124,
        139, 106, 139, 92, 117, 147, 82, 134, 149, 110, 157, 140, 133, 149, 120, 151, 106, 117, 141, 99, 128, 104, 123,
        134, 90, 134, 157, 109, 154, 145, 119, 138, 119, 139, 102, 111, 154, 92, 121, 163, 110, 137, 154, 131, 157,
        126, 154, 148, 120, 145, 110, 134, 102, 102, 131, 95, 121, 111, 119, 131, 104, 130, 141, 125, 171, 129, 127,
        144, 103, 130, 87, 94, 137, 78, 100, 146, 119, 125, 138, 141, 165, 111, 143, 156, 101, 133, 95, 108, 112, 87,
        133, 104, 128, 173, 109, 148, 193, 112,
    ];
    let given = pixels(9, 6);
    assert_eq!(resampled(&Raster { height: 9, width: 6, pixels: &given }, 4, 12), wanted);
    let third: [u8; 36] = [
        119, 86, 123, 148, 158, 112, 91, 137, 174, 120, 86, 123, 129, 166, 113, 88, 131, 168, 113, 85, 122, 133, 140,
        87, 116, 130, 167, 171, 79, 116, 125, 141, 95, 90, 130, 167,
    ];
    let long = pixels(3, 12);
    assert_eq!(resampled(&Raster { height: 3, width: 12, pixels: &long }, 3, 4), third);
}

#[test]
fn a_prompt_puts_the_picture_between_its_words_and_places_every_token() -> Tested {
    let tokens = tokens()?;
    let row = ReaderPrompt::of(&tokens, ReadingAsk::Text)?.row([2, 3]);
    assert_eq!(row.ids, [3, 7, 8, 4, 5, 5, 5, 5, 5, 5, 6, 9, 8, 10, 8]);
    assert_eq!(row.pictured, [0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0]);
    let seen = [[4, 4, 4], [4, 4, 5], [4, 4, 6], [4, 5, 4], [4, 5, 5], [4, 5, 6]];
    let words = |places: std::ops::Range<i64>| places.map(|place| [place; 3]).collect::<Vec<[i64; 3]>>();
    assert_eq!(row.places, [words(0..4), seen.to_vec(), words(7..12)].concat());
    assert_eq!(row.next, 12);
    let tall = ReaderPrompt::of(&tokens, ReadingAsk::Table)?.row([4, 1]);
    assert_eq!(tall.ids.get(8..), Some(&[6, 11, 12, 8, 10, 8][..]));
    assert_eq!((tall.places.get(8), tall.next), (Some(&[8; 3]), 14));
    let asked = |ask: ReadingAsk| ReaderPrompt::of(&tokens, ask).map(|prompt| prompt.row([1, 1]).ids);
    assert_eq!(asked(ReadingAsk::Formula)?, [3, 7, 8, 4, 5, 6, 13, 12, 8, 10, 8]);
    assert_eq!(asked(ReadingAsk::Chart)?, [3, 7, 8, 4, 5, 6, 14, 12, 8, 10, 8]);
    assert_eq!(end_token(&tokens)?, 2);
    Ok(())
}

#[test]
fn a_tokenizer_without_the_picture_token_is_refused_for_a_prompt() -> Tested {
    let lacking =
        Tokens::load(reader_tokenizer().replace("IMAGE_PLACEHOLDER", "IMAGE_HOLDER").as_bytes(), MOST_PROMPT)?;
    let said = ReaderPrompt::of(&lacking, ReadingAsk::Text).err().map(|unfit| unfit.to_string());
    let wanted = "the model's tokenizer.json cannot be used: lacks the token `<|IMAGE_PLACEHOLDER|>`, which a reading \
                  model's prompt needs";
    assert_eq!(said.as_deref(), Some(wanted));
    Ok(())
}

#[test]
fn prompts_of_different_lengths_are_padded_on_the_left_and_carry_their_features() -> Tested {
    let prompt = ReaderPrompt::of(&tokens()?, ReadingAsk::Text)?;
    let rows = [prompt.row([1, 2]), prompt.row([1, 1])];
    let batch = PromptBatch::of(&rows, &[vec![1.0, 2.0, 3.0, 4.0], vec![5.0, 6.0]], 2, Shapes::Exact);
    assert_eq!(batch.tokens, 11);
    assert_eq!(batch.ids, [3, 7, 8, 4, 5, 5, 6, 9, 8, 10, 8, 0, 3, 7, 8, 4, 5, 6, 9, 8, 10, 8]);
    assert_eq!(batch.real, [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
    assert_eq!(batch.pictured, [0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]);
    let first_number = [0, 1, 2, 3, 4, 4, 6, 7, 8, 9, 10, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    let last_number = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    assert_eq!(batch.positions.get(..22), Some(&first_number[..]));
    assert_eq!(batch.positions.get(44..), Some(&last_number[..]));
    let mut features = vec![0.0; 44];
    features.splice(8..12, [1.0, 2.0, 3.0, 4.0]);
    features.splice(32..34, [5.0, 6.0]);
    assert_eq!(batch.features, features);
    Ok(())
}

#[test]
fn writing_keeps_each_rows_words_until_its_end_token_and_moves_every_place_on() -> Tested {
    let prompt = ReaderPrompt::of(&tokens()?, ReadingAsk::Text)?;
    let mut writing = RowsWriting::seats(2, &[2], MOST_WORDS_A_ROW);
    writing.seat(0, &prompt.row([1, 2]));
    writing.seat(1, &prompt.row([1, 1]));
    writing.note_at(&[0, 1], &[21, 2]);
    assert!(!writing.done());
    let step = writing.step(2);
    assert_eq!((step.tokens, step.ids.clone(), step.real.clone()), (1, vec![21, 2], vec![1, 1]));
    assert_eq!(step.positions, [11, 10, 11, 10, 11, 10]);
    assert_eq!((step.features.len(), step.pictured), (4, vec![0, 0]));
    writing.note_at(&[0, 1], &[22, 23]);
    assert_eq!(writing.step(2).positions, [12, 11, 12, 11, 12, 11]);
    writing.note_at(&[0, 1], &[2, 24]);
    assert!(writing.done());
    let whole = |words: &[u32]| RowWritten { words: words.to_vec(), whole: true };
    assert_eq!([writing.taken(0), writing.taken(1)], [whole(&[21, 22]), whole(&[])]);
    Ok(())
}

#[test]
fn writing_keeps_no_more_rows_than_its_most_and_ends_a_row_at_its_most_words() -> Tested {
    let prompt = ReaderPrompt::of(&tokens()?, ReadingAsk::Text)?;
    let mut writing = RowsWriting::seats(MOST_ROWS_WRITING.saturating_add(1), &[2], MOST_WORDS_A_ROW);
    let all: Vec<usize> = (0..=MOST_ROWS_WRITING).collect();
    for row in &all {
        writing.seat(*row, &prompt.row([1, 1]));
    }
    assert_eq!(writing.step(1).ids.len(), MOST_ROWS_WRITING);
    for _ in 1..MOST_WORDS_A_ROW {
        writing.note_at(&all, &[21; MOST_ROWS_WRITING]);
    }
    assert!(!writing.done());
    writing.note_at(&all, &[21; MOST_ROWS_WRITING]);
    assert!(writing.done());
    writing.note_at(&all, &[21; MOST_ROWS_WRITING]);
    let RowWritten { words, whole } = writing.taken(0);
    assert_eq!((writing.rested().len(), words.len(), whole), (MOST_ROWS_WRITING, MOST_WORDS_A_ROW, false));
    Ok(())
}

struct Region {
    height: usize,
    width: usize,
    ask: ReadingAsk,
}

fn reference(bench: &Bench, tokens: &Tokens, region: &Region) -> Result<String, Box<dyn std::error::Error>> {
    let given = pixels(region.height, region.width);
    let [height, width] = fitted(region.height, region.width, SIGHT_PATCH * SIGHT_MERGE, TINY).ok_or("no size")?;
    let fit = resampled(&Raster { height: region.height, width: region.width, pixels: &given }, height, width);
    let (rows, columns) = (height.div_euclid(SIGHT_PATCH), width.div_euclid(SIGHT_PATCH));
    let mut features = sighted(&bench.reader, &PictureGiven { rows, columns, pixels: &fit }).into_iter();
    let row =
        ReaderPrompt::of(tokens, region.ask)?.row([rows.div_euclid(SIGHT_MERGE), columns.div_euclid(SIGHT_MERGE)]);
    let mut prompt = Vec::new();
    for ((id, pictured), place) in row.ids.iter().zip(&row.pictured).zip(&row.places) {
        let sight = if *pictured == 1 {
            TokenSight::Picture(features.next().ok_or("too few features")?)
        } else {
            TokenSight::Word(u32::try_from(*id)?)
        };
        prompt.push(PromptToken { sight, place: place.map(|number| u32::try_from(number).unwrap_or(u32::MAX)) });
    }
    let words = recited(&bench.reader, &prompt, MOST_WORDS);
    let kept: Vec<u32> = words.into_iter().take_while(|word| *word != 2).collect();
    Ok(tokens.text(&kept)?)
}

#[test]
fn regions_of_different_sizes_and_asks_are_read_as_the_reference_reads_each() -> Tested {
    let bench = bench()?;
    let files = processor_files(&bench.single);
    let settings = |batching: ReaderBatching| ReaderSettings {
        grid: GRID,
        sizing: PictureSizing::Within(TINY),
        hidden: READER_HIDDEN,
        layers: READER_LAYERS,
        most_tokens: MOST_WORDS,
        batching,
    };
    let runtime = sift_testkit::runtime::shared()?;
    let mut reader = RegionReader::open(runtime, &files, tokens()?, settings(ReaderBatching::whole(3)))?;
    let parts = ReaderBatching { rows: 2, sight_rows: 2, prompt_rows: 1, room: 3, hands: 1, shapes: Shapes::Exact };
    let many_hands = ReaderBatching { hands: 3, ..ReaderBatching::whole(3) };
    let mut by_hands = RegionReader::open(runtime, &files, tokens()?, settings(many_hands))?;
    let mut by_parts = RegionReader::open(runtime, &files, tokens()?, settings(parts))?;
    let regions = [
        Region { height: 8, width: 12, ask: ReadingAsk::Text },
        Region { height: 5, width: 7, ask: ReadingAsk::Table },
        Region { height: 9, width: 6, ask: ReadingAsk::Chart },
    ];
    let held: Vec<Vec<u8>> = regions.iter().map(|region| pixels(region.height, region.width)).collect();
    let asked: Vec<RegionAsked<'_>> = regions
        .iter()
        .zip(&held)
        .map(|(region, pixels)| RegionAsked {
            raster: Raster { height: region.height, width: region.width, pixels },
            ask: region.ask,
        })
        .collect();
    let tokens = tokens()?;
    let wanted: Vec<String> =
        regions.iter().map(|region| reference(&bench, &tokens, region)).collect::<Result<_, _>>()?;
    assert_eq!(reader.read(&asked)?, wanted);
    assert_eq!(by_parts.read(&asked)?, wanted);
    assert_eq!(by_hands.read(&asked)?, wanted);
    assert_eq!(reader.read(&[])?, Vec::<String>::new());
    let crowd = MOST_ROWS_WRITING.saturating_add(3);
    let many: Vec<RegionAsked<'_>> =
        asked.iter().cycle().take(crowd).map(|one| RegionAsked { raster: one.raster, ask: one.ask }).collect();
    let all: Vec<String> = wanted.iter().cycle().take(crowd).cloned().collect();
    assert_eq!(reader.read(&many)?, all);
    let slanted =
        RegionAsked { raster: Raster { height: 1, width: 300, pixels: &pixels(1, 300) }, ask: ReadingAsk::Text };
    let said = reader.read(&[slanted]).err().map(|error| error.to_string());
    let refusal =
        "a picture of 300 by 1 pixels is empty or more than 200 times as long as wide: the reader cannot take it";
    assert_eq!(said.as_deref(), Some(refusal));
    Ok(())
}

#[test]
fn the_regions_of_a_batch_are_shared_out_so_that_no_hand_prepares_more_than_its_share() {
    assert_eq!(work_groups(64, 16), vec![4; 16]);
    assert_eq!(work_groups(5, 3), vec![2, 2, 1]);
    assert_eq!(work_groups(3, 8), vec![1, 1, 1]);
    assert_eq!(work_groups(7, 1), vec![7]);
    assert_eq!(work_groups(7, 0), vec![7]);
    assert_eq!(work_groups(0, 4), Vec::<usize>::new());
    let unprepared = Breakdown::Unprepared(Lost::Broke(String::from("a fault of its own")));
    let said = "the reader's pictures could not be prepared: the work broke off: a fault of its own";
    assert_eq!(unprepared.to_string(), said);
}

pub(crate) fn reader_on(
    files: &ReaderFiles<'_>,
    batching: ReaderBatching,
) -> Result<RegionReader, Box<dyn std::error::Error>> {
    let settings = ReaderSettings {
        grid: GRID,
        sizing: PictureSizing::Within(TINY),
        hidden: READER_HIDDEN,
        layers: READER_LAYERS,
        most_tokens: MOST_WORDS,
        batching,
    };
    Ok(RegionReader::open(sift_testkit::runtime::shared()?, files, tokens()?, settings)?)
}

fn reader_with(bench: &Bench, batching: ReaderBatching) -> Result<RegionReader, Box<dyn std::error::Error>> {
    reader_on(&processor_files(&bench.single), batching)
}

#[test]
fn a_region_seated_beside_others_at_work_reads_as_it_does_alone() -> Tested {
    let bench = bench()?;
    let few = ReaderBatching { rows: 3, sight_rows: 2, prompt_rows: 2, room: 2, hands: 1, shapes: Shapes::Exact };
    let (mut reader, mut alone) = (reader_with(&bench, few)?, reader_with(&bench, ReaderBatching::whole(3))?);
    let regions = [
        Region { height: 5, width: 7, ask: ReadingAsk::Text },
        Region { height: 30, width: 44, ask: ReadingAsk::Table },
        Region { height: 8, width: 12, ask: ReadingAsk::Chart },
        Region { height: 4, width: 4, ask: ReadingAsk::Formula },
        Region { height: 22, width: 9, ask: ReadingAsk::Text },
        Region { height: 6, width: 6, ask: ReadingAsk::Text },
    ];
    let held: Vec<Vec<u8>> = regions.iter().map(|region| pixels(region.height, region.width)).collect();
    let asked: Vec<RegionAsked<'_>> = regions
        .iter()
        .zip(&held)
        .map(|(region, pixels)| RegionAsked {
            raster: Raster { height: region.height, width: region.width, pixels },
            ask: region.ask,
        })
        .collect();
    let end = end_token(&tokens()?)?;
    let mut seats = ReadingSeats::begin(&mut reader, 3, &[end])?;
    assert_eq!((seats.free(), seats.idle()), (3, true));
    let (mut read, mut waiting, mut beside) = (Vec::new(), asked.as_slice(), 0);
    while !waiting.is_empty() || !seats.idle() {
        let (now, later) = waiting.split_at(waiting.len().min(seats.free()).min(1));
        beside = beside.max(3_usize.saturating_sub(seats.free()).saturating_add(now.len()));
        read.extend(seats.turn(&mut reader, now)?);
        waiting = later;
    }
    read.sort_by_key(|done| done.ticket);
    let written: Vec<Vec<u32>> = read.iter().map(|done| done.words.clone()).collect();
    assert_eq!(written, alone.words(&asked)?);
    assert_eq!(beside, 3);
    let shares: Vec<usize> = read.iter().map(|done| done.sure.len()).collect();
    let noted: Vec<usize> =
        written.iter().map(|words| words.len().saturating_add(usize::from(words.len() < MOST_WORDS))).collect();
    assert_eq!(shares, noted);
    let mut full = ReadingSeats::begin(&mut reader, 1, &[end])?;
    let refused = full.turn(&mut reader, asked.get(..2).unwrap_or_default()).err().map(|fault| fault.to_string());
    assert_eq!(refused.as_deref(), Some("the reader was given 2 regions for 1 free seats"));
    Ok(())
}

#[test]
fn a_row_or_a_ticket_that_is_not_there_has_written_nothing_and_to_stop_it_stops_no_other() -> Tested {
    let mut writing = RowsWriting::seats(1, &[2], MOST_WORDS_A_ROW);
    let before = writing.done();
    writing.stop(1);
    assert_eq!((writing.words(1).len(), writing.done()), (0, before));
    let bench = bench()?;
    let mut reader = reader_with(&bench, ReaderBatching::whole(1))?;
    let mut seats = ReadingSeats::begin(&mut reader, 1, &[])?;
    seats.stop(9);
    assert_eq!((seats.written(9).len(), seats.free()), (0, 1));
    Ok(())
}
