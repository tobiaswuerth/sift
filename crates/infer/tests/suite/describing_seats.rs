use sift_infer::asking::SeatPrompts;
use sift_infer::batching::ReaderBatching;
use sift_infer::describer::{PictureDescriber, describing_parts, describing_reader};
use sift_infer::describing::DescriberPrompt;
use sift_infer::patches::Raster;
use sift_infer::prompting::{MOST_WORDS_A_ROW, PromptRow, ReadingAsk, RowWritten, RowsWriting};
use sift_infer::reader_files::processor_files;
use sift_infer::regions::{RegionAsked, seated};
use sift_infer::rounding::Shapes;
use sift_infer::session::decoding::ReaderFiles;
use sift_model::package::Device;
use sift_model::tokens::Tokens;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_describer::{TOWER_MERGE, TOWER_PATCH};
use sift_testkit::tiny_reader::reader_tokenizer;

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::reading_refill::{SeatFlaw, flawed_seat};

const BLOCK: usize = TOWER_PATCH * TOWER_MERGE;
const ANSWER_ENDS: [i64; 2] = [1, 3];
const MOST: usize = 40;
const MISREAD: &str = "the reference check failed at place 0 of what the reader writes";
const SEATS: ReaderBatching =
    ReaderBatching { rows: 2, sight_rows: 2, prompt_rows: 2, room: 8, hands: 1, shapes: Shapes::Exact };
const SHOWN: [[usize; 2]; 5] = [[2, 3], [1, 2], [3, 1], [1, 1], [2, 2]];

struct Shot {
    height: usize,
    width: usize,
    pixels: Vec<u8>,
}

fn shot(seed: u64, [rows, columns]: [usize; 2]) -> Shot {
    let mut seeded = Seeded::new(seed);
    let (height, width) = (rows.saturating_mul(BLOCK), columns.saturating_mul(BLOCK));
    let count = height.saturating_mul(width).saturating_mul(3);
    let pixels = (0..count).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect();
    Shot { height, width, pixels }
}

impl Shot {
    fn raster(&self) -> Raster<'_> {
        Raster { height: self.height, width: self.width, pixels: &self.pixels }
    }
}

#[test]
fn a_describer_on_two_seats_writes_of_each_picture_what_it_writes_of_it_alone() -> Tested {
    let bench = describer_bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let shots: Vec<Shot> = (3_u64..).zip(SHOWN).map(|(seed, blocks)| shot(seed, blocks)).collect();
    let mut alone = PictureDescriber::of(runtime, &bench.package, Device::Cpu)?;
    let mut wanted = Vec::new();
    for shot in &shots {
        wanted.push(alone.written(&shot.raster(), &ANSWER_ENDS, MOST)?.words);
    }
    let mut seated = describing_reader(runtime, &bench.package, Device::Cpu, SEATS)?.bounded(MOST);
    let asked: Vec<RegionAsked<'_>> =
        shots.iter().map(|shot| RegionAsked { raster: shot.raster(), ask: ReadingAsk::Text }).collect();
    assert_eq!(seated.words(&asked)?, wanted);
    let lengths: Vec<usize> = wanted.iter().map(Vec::len).collect();
    assert_eq!(lengths, [13, 0, MOST, MOST, MOST]);
    let checked = describing_reader(runtime, &bench.package, Device::Cpu, SEATS)?.checked(bench.package.reference());
    assert_eq!(checked.err().map(|fault| fault.to_string()), None);
    let mut other = bench.package.reference().clone();
    other.sure = other.sure.iter().map(|_| 1.0).collect();
    let refused = describing_reader(runtime, &bench.package, Device::Cpu, SEATS)?.checked(&other);
    assert_eq!(refused.err().map(|fault| fault.to_string()).as_deref(), Some(MISREAD));
    Ok(())
}

#[test]
fn a_row_ends_at_any_of_its_end_tokens_and_rests_on_the_first_of_them() {
    let mut writing = RowsWriting::seats(3, &[2, 5], MOST_WORDS_A_ROW);
    let prompt = PromptRow { ids: vec![9], pictured: vec![0], places: vec![[0; 3]], next: 1 };
    for row in 0..3 {
        writing.seat(row, &prompt);
    }
    writing.note_at(&[0, 1, 2], &[7, 5, 2]);
    assert_eq!(writing.rested(), [1, 2]);
    writing.note_at(&[0, 1, 2], &[5, 7, 7]);
    assert!(writing.done());
    let taken: Vec<RowWritten> = (0..3).map(|row| writing.taken(row)).collect();
    let ended = |words: &[u32]| RowWritten { words: words.to_vec(), whole: true };
    assert_eq!(taken, [ended(&[7]), ended(&[]), ended(&[])]);
    let unended = RowsWriting::seats(2, &[], MOST_WORDS_A_ROW).step(1);
    assert_eq!(unended.ids, [-1, -1]);
    assert_eq!(RowsWriting::seats(2, &[2, 5], MOST_WORDS_A_ROW).step(1).ids, [2, 2]);
}

#[test]
fn a_tokenizer_without_the_end_tokens_of_a_describing_model_is_refused_with_the_token_it_lacks() -> Tested {
    let bench = describer_bench()?;
    let own = Tokens::load(bench.package.tokenizer(), 64)?;
    let prompts = SeatPrompts::Describer(DescriberPrompt::of(&own)?);
    assert_eq!(prompts.ends(&own)?, [3, 1]);
    let other = Tokens::load(reader_tokenizer().as_bytes(), 64)?;
    let refused = prompts.ends(&other).map_err(|unfit| unfit.to_string());
    let lacking = "the model's tokenizer.json cannot be used: lacks the token `<|im_end|>`, at which a describing \
                   model ends";
    assert_eq!(refused.err().as_deref(), Some(lacking));
    assert_eq!(SeatPrompts::Reader.ends(&other)?, [2]);
    Ok(())
}

#[test]
fn what_a_seat_does_to_a_row_after_the_model_s_own_end_does_not_refuse_a_describer() -> Tested {
    let bench = describer_bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let (reference, pieces) = (bench.package.reference().clone(), bench.package.files(Device::Cpu));
    let ends = SeatPrompts::Describer(DescriberPrompt::of(&Tokens::load(bench.package.tokenizer(), 64)?)?);
    let ended = reference.until(&ends.ends(&Tokens::load(bench.package.tokenizer(), 64)?)?);
    assert!(ended.words.len() < reference.words.len());
    let folder = tempfile::tempdir()?;
    let seat = folder.path().join("seat.onnx");
    std::fs::write(&seat, flawed_seat(SeatFlaw::DimsWhoSitsBeside(0.0))?)?;
    let flawed = ReaderFiles { seat: &seat, ..processor_files(&pieces) };
    let few = ReaderBatching { room: 2, ..SEATS };
    let kept = seated(runtime, &flawed, describing_parts(&bench.package, few)?)?.checked(&reference);
    assert_eq!(kept.err().map(|fault| fault.to_string()), None);
    Ok(())
}
