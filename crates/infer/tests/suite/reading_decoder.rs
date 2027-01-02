use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::rounding::Shapes;
use sift_infer::session::Breakdown;
use sift_infer::session::decoding::{Decoding, DecodingSizes, ReaderFiles, TokensFed, WordsChosen};
use sift_infer::session::opening::ReaderRoute;
use sift_infer::session::reseating::{SeatsFilled, begin, fold, reseat};
use sift_model::package::{Device, Trust};
use sift_model::reading_package::{ReaderPieces, ReadingPackage};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::recited::{PromptToken, TokenSight, next_share, recited};
use sift_testkit::tiny_reader::{READER_HIDDEN, READER_LAYERS, TinyReader, published};

use crate::Tested;

pub(crate) struct Bench {
    pub(crate) reader: TinyReader,
    pub(crate) single: ReaderPieces,
    pub(crate) half: ReaderPieces,
    pub(crate) package: ReadingPackage,
    _kept: tempfile::TempDir,
}

impl Bench {
    pub(crate) fn folder(&self) -> std::path::PathBuf {
        self.single.decoder.ancestors().nth(2).map_or_else(std::path::PathBuf::new, Path::to_path_buf)
    }
}

pub(crate) fn bench() -> Result<Bench, Box<dyn std::error::Error>> {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    let reader = published(&source)?;
    let packed = sift_infer::pack::pack(&source, &kept.path().join("packed"), 1, sift_testkit::runtime::shared()?)?;
    let package = opened_reader(&packed.path)?;
    let (single, half) = (package.files(Device::Cpu), package.files(Device::Gpu));
    Ok(Bench { reader, single, half, package, _kept: kept })
}

pub(crate) fn opened_reader(folder: &Path) -> Result<ReadingPackage, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    Ok(ReadingPackage::open(&Disk::from(Arc::clone(&clock)), folder, Trust::Contents, deadline)?)
}

fn prompted(decoding: &mut Decoding, fed: &TokensFed<'_>) -> Result<WordsChosen, Breakdown> {
    let rows = fed.ids.len().checked_div(fed.tokens).unwrap_or(0);
    begin(decoding, rows)?;
    let seats: Vec<usize> = (0..rows).collect();
    reseat(decoding, &SeatsFilled { seats: &seats, idle: &[], fed })
}

const fn word(id: u32, place: u32) -> PromptToken {
    PromptToken { sight: TokenSight::Word(id), place: [place; 3] }
}

fn prompts() -> Vec<Vec<PromptToken>> {
    let picture: Vec<f32> = (0_u16..).take(READER_HIDDEN).map(|at| f32::from(at % 7) / 5.0 - 0.6).collect();
    let pictured = PromptToken { sight: TokenSight::Picture(picture), place: [1, 4, 2] };
    vec![
        vec![word(5, 0), word(9, 1), word(3, 2), word(17, 3)],
        vec![word(8, 0), pictured, word(21, 2)],
        vec![word(30, 0)],
    ]
}

#[derive(Default)]
struct Batch {
    ids: Vec<i64>,
    features: Vec<f32>,
    pictured: Vec<i64>,
    real: Vec<i64>,
    places: [Vec<i64>; 3],
}

impl Batch {
    fn push(&mut self, token: Option<&PromptToken>) {
        let blank = vec![0.0; READER_HIDDEN];
        let (id, features, pictured) = match token.map(|token| &token.sight) {
            Some(TokenSight::Word(id)) => (i64::from(*id), blank, 0),
            Some(TokenSight::Picture(features)) => (0, features.clone(), 1),
            None => (0, blank, 0),
        };
        self.ids.push(id);
        self.features.extend(features);
        self.pictured.push(pictured);
        self.real.push(i64::from(token.is_some()));
        let place = token.map_or([0; 3], |token| token.place);
        self.places.iter_mut().zip(place).for_each(|(numbers, number)| numbers.push(i64::from(number)));
    }

    fn fed<'a>(&'a self, tokens: usize, positions: &'a [i64]) -> TokensFed<'a> {
        TokensFed {
            tokens,
            ids: &self.ids,
            features: &self.features,
            pictured: &self.pictured,
            positions,
            real: &self.real,
        }
    }
}

pub(crate) fn processor_files(graphs: &ReaderPieces) -> ReaderFiles<'_> {
    ReaderFiles {
        decoder: &graphs.decoder,
        prompter: None,
        fold: &graphs.fold,
        seat: &graphs.seat,
        stack: &graphs.stack,
        blank: &graphs.blank,
        sight: &graphs.sight,
        route: ReaderRoute::Processor,
    }
}

pub(crate) fn written(
    graphs: &ReaderPieces,
    prompts: &[Vec<PromptToken>],
    room: usize,
) -> Result<Vec<Vec<u32>>, Box<dyn std::error::Error>> {
    written_in(
        graphs,
        prompts,
        DecodingSizes { layers: READER_LAYERS, room, prompt_rows: usize::MAX, shapes: Shapes::Exact },
    )
}

fn written_in(
    graphs: &ReaderPieces,
    prompts: &[Vec<PromptToken>],
    sizes: DecodingSizes,
) -> Result<Vec<Vec<u32>>, Box<dyn std::error::Error>> {
    let runtime = sift_testkit::runtime::shared()?;
    let mut decoding = Decoding::open(runtime, &processor_files(graphs), sizes)?;
    let longest = prompts.iter().map(Vec::len).max().unwrap_or(0);
    let mut batch = Batch::default();
    for prompt in prompts {
        let padding = longest.saturating_sub(prompt.len());
        for _ in 0..padding {
            batch.push(None);
        }
        for token in prompt {
            batch.push(Some(token));
        }
    }
    let mut chosen = prompted(&mut decoding, &batch.fed(longest, &batch.places.concat()))?;
    let mut words: Vec<Vec<u32>> = chosen.ids.iter().map(|id| vec![u32::try_from(*id).unwrap_or(u32::MAX)]).collect();
    let mut places: Vec<u32> =
        prompts.iter().map(|prompt| prompt.iter().flat_map(|token| token.place).max().unwrap_or(0)).collect();
    for written in 1..WORDS {
        if written > 1 && written.saturating_sub(1).checked_rem(sizes.room) == Some(0) {
            fold(&mut decoding, &[])?;
        }
        let mut step = Batch::default();
        for (id, place) in chosen.ids.iter().zip(places.iter_mut()) {
            *place = place.saturating_add(1);
            step.push(Some(&word(u32::try_from(*id).unwrap_or(u32::MAX), *place)));
        }
        chosen = decoding.step(&step.fed(1, &step.places.concat()))?;
        words.iter_mut().zip(&chosen.ids).for_each(|(row, id)| row.push(u32::try_from(*id).unwrap_or(u32::MAX)));
    }
    Ok(words)
}

pub(crate) const WORDS: usize = 9;

fn recited_all(bench: &Bench) -> Vec<Vec<u32>> {
    prompts().iter().map(|prompt| recited(&bench.reader, prompt, WORDS)).collect()
}

#[test]
fn the_packed_decoder_writes_what_the_reference_decoder_writes_for_rows_of_different_lengths() -> Tested {
    let bench = bench()?;
    assert_eq!(written(&bench.single, &prompts(), 3)?, recited_all(&bench));
    Ok(())
}

#[test]
fn the_packed_decoder_is_as_sure_of_its_first_words_as_the_reference_in_both_precisions() -> Tested {
    let bench = bench()?;
    let sizes = DecodingSizes { layers: READER_LAYERS, room: 3, prompt_rows: 1, shapes: Shapes::Exact };
    for (graphs, near) in [(&bench.single, 1.0e-5), (&bench.half, 2.0e-3)] {
        let mut decoding = Decoding::open(sift_testkit::runtime::shared()?, &processor_files(graphs), sizes)?;
        for prompt in prompts() {
            let mut batch = Batch::default();
            for token in &prompt {
                batch.push(Some(token));
            }
            let chosen = prompted(&mut decoding, &batch.fed(prompt.len(), &batch.places.concat()))?;
            let (wanted, sure) = (next_share(&bench.reader, &prompt), chosen.sure.first().copied().unwrap_or(0.0));
            assert!((sure - wanted).abs() < near, "sure by {sure}, where the reference is by {wanted}");
        }
    }
    Ok(())
}

const FIRM_WORDS: [usize; 3] = [9, 5, 9];

fn firm(rows: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
    rows.into_iter().zip(FIRM_WORDS).map(|(row, firm)| row.into_iter().take(firm).collect()).collect()
}

#[test]
fn the_half_precision_decoder_writes_the_same_words_until_two_words_all_but_tie() -> Tested {
    let bench = bench()?;
    assert_eq!(firm(written(&bench.half, &prompts(), 3)?), firm(recited_all(&bench)));
    Ok(())
}

#[test]
fn the_room_of_the_recent_block_changes_no_word() -> Tested {
    let bench = bench()?;
    let wanted = recited_all(&bench);
    for room in [1, 2, 5, 16] {
        assert_eq!(written(&bench.single, &prompts(), room)?, wanted, "a recent block of {room}");
    }
    Ok(())
}

#[test]
fn a_prompt_taken_a_few_rows_at_a_time_and_stacked_writes_what_one_taken_whole_writes() -> Tested {
    let bench = bench()?;
    let wanted = recited_all(&bench);
    for prompt_rows in [1, 2] {
        for graphs in [&bench.single, &bench.half] {
            let sizes = DecodingSizes { layers: READER_LAYERS, room: 3, prompt_rows, shapes: Shapes::Exact };
            let whole = written(graphs, &prompts(), 3)?;
            assert_eq!(written_in(graphs, &prompts(), sizes)?, whole, "parts of {prompt_rows}");
        }
        let sizes = DecodingSizes { layers: READER_LAYERS, room: 3, prompt_rows, shapes: Shapes::Exact };
        assert_eq!(written_in(&bench.single, &prompts(), sizes)?, wanted, "parts of {prompt_rows}");
    }
    Ok(())
}

#[test]
fn a_session_opened_for_more_layers_than_the_graphs_hold_says_which_output_is_missing() -> Tested {
    let bench = bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let graphs = &bench.single;
    let sizes =
        DecodingSizes { layers: READER_LAYERS.saturating_add(1), room: 3, prompt_rows: 8, shapes: Shapes::Exact };
    let mut decoding = Decoding::open(runtime, &processor_files(graphs), sizes)?;
    let mut batch = Batch::default();
    batch.push(Some(&word(5, 0)));
    let said = prompted(&mut decoding, &batch.fed(1, &batch.places.concat())).err().map(|error| error.to_string());
    assert_eq!(said.as_deref(), Some(MISSING));
    Ok(())
}

const MISSING: &str = "the graph answered a shape sift cannot read: no output ok2";

#[test]
fn rows_are_not_seated_anew_between_two_joins_while_a_row_is_at_work() -> Tested {
    let bench = bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let sizes = DecodingSizes { layers: READER_LAYERS, room: 3, prompt_rows: 8, shapes: Shapes::Exact };
    let mut decoding = Decoding::open(runtime, &processor_files(&bench.single), sizes)?;
    let mut batch = Batch::default();
    batch.push(Some(&word(5, 0)));
    let places = batch.places.concat();
    let fed = batch.fed(1, &places);
    begin(&mut decoding, 2)?;
    reseat(&mut decoding, &SeatsFilled { seats: &[0], idle: &[1], fed: &fed })?;
    let mut step = Batch::default();
    step.push(Some(&word(7, 1)));
    step.push(Some(&word(7, 1)));
    decoding.step(&step.fed(1, &step.places.concat()))?;
    let midway = reseat(&mut decoding, &SeatsFilled { seats: &[1], idle: &[], fed: &fed });
    let said = midway.err().map(|fault| fault.to_string());
    let wanted = "the reader's rows were to be seated anew after 1 steps, between two joins of its words";
    assert_eq!(said.as_deref(), Some(wanted));
    let rested = reseat(&mut decoding, &SeatsFilled { seats: &[1], idle: &[0], fed: &fed })?;
    assert_eq!(rested.ids.len(), 1);
    let beyond = reseat(&mut decoding, &SeatsFilled { seats: &[9], idle: &[0, 1], fed: &fed });
    assert!(matches!(beyond, Err(Breakdown::Runtime(_))), "a seat that is no row is the runtime's to refuse");
    Ok(())
}

#[test]
fn a_word_is_not_written_while_the_newest_words_wait_to_be_joined_to_the_older_ones() -> Tested {
    let bench = bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let sizes = DecodingSizes { layers: READER_LAYERS, room: 1, prompt_rows: 8, shapes: Shapes::Exact };
    let mut decoding = Decoding::open(runtime, &processor_files(&bench.single), sizes)?;
    let mut batch = Batch::default();
    batch.push(Some(&word(5, 0)));
    let first = prompted(&mut decoding, &batch.fed(1, &batch.places.concat()))?;
    let mut step = Batch::default();
    step.push(Some(&word(7, 1)));
    let places = step.places.concat();
    let second = decoding.step(&step.fed(1, &places))?;
    let unfolded = decoding.step(&step.fed(1, &places)).err().map(|fault| fault.to_string());
    let wanted = "the reader was to write on while its 1 newest words were not joined to the older ones";
    assert_eq!(unfolded.as_deref(), Some(wanted));
    fold(&mut decoding, &[])?;
    let third = decoding.step(&step.fed(1, &places))?;
    assert_eq!([first.ids.len(), second.ids.len(), third.ids.len()], [1, 1, 1]);
    Ok(())
}
