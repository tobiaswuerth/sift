use sift_infer::batching::ReaderBatching;
use sift_infer::regions::{REFERENCE_WORDS, RegionReader};
use sift_infer::rounding::Shapes;
use sift_infer::session::decoding::{Decoding, DecodingSizes, ReaderFiles};
use sift_infer::session::opening::ReaderRoute;
use sift_model::package::Device;
use sift_model::reading_package::ReadingReference;
use sift_testkit::tiny_reader::{
    READER_HIDDEN, READER_LAYERS, READER_WORDS, SIGHT_LEAST, SIGHT_MERGE, SIGHT_MOST, SIGHT_PATCH, SIGHT_SIDE,
    published,
};

use std::path::PathBuf;
use std::process::Command;

use sift_testkit::tiny::{TinyModel, write};

use crate::Tested;
use crate::reading_decoder::{bench, opened_reader, processor_files};
use crate::rig::runtime_folder;

fn thin(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[test]
fn a_packed_reader_states_its_shape_and_reads_its_reference_again_whatever_the_room() -> Tested {
    let bench = bench()?;
    let recipe = bench.package.recipe();
    assert_eq!(
        [recipe.vocabulary, recipe.layers, recipe.hidden],
        [READER_WORDS, READER_LAYERS, READER_HIDDEN].map(thin)
    );
    assert_eq!([recipe.patch, recipe.merge, recipe.side], [SIGHT_PATCH, SIGHT_MERGE, SIGHT_SIDE].map(thin));
    assert_eq!(
        [recipe.least_pixels, recipe.most_pixels, recipe.most_words],
        [thin(SIGHT_LEAST), thin(SIGHT_MOST), 4096]
    );
    let reference = bench.package.reference();
    assert_eq!((reference.height, reference.width, reference.words.len()), (48, 160, REFERENCE_WORDS));
    let runtime = sift_testkit::runtime::shared()?;
    for room in [1, 5, 64] {
        let batching = ReaderBatching::whole(room);
        let mut reader = RegionReader::of(runtime, &bench.package, Device::Cpu, batching)?.checked(reference)?;
        assert_eq!(reader.reread(reference)?.words, reference.words, "a recent block of {room}");
    }
    Ok(())
}

#[test]
fn a_reader_whose_shares_are_not_its_reference_s_is_refused_and_a_word_that_parts_ends_the_check() -> Tested {
    let bench = bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let reference = bench.package.reference();
    assert_eq!(reference.sure.len(), REFERENCE_WORDS);
    let refused = |other: ReadingReference| {
        let opened = RegionReader::of(runtime, &bench.package, Device::Cpu, ReaderBatching::whole(8));
        opened.and_then(|reader| reader.checked(&other)).err().map(|fault| fault.to_string())
    };
    let mut parted = reference.clone();
    if let Some(word) = parted.words.get_mut(3) {
        *word = word.wrapping_add(1);
    }
    assert_eq!(refused(parted), None);
    let mut shifted = reference.clone();
    if let Some(share) = shifted.sure.get_mut(3) {
        *share = if *share > 0.5 { *share - 0.25 } else { *share + 0.25 };
    }
    let said = "the reference check failed at place 3 of what the reader writes";
    assert_eq!(refused(shifted).as_deref(), Some(said));
    let words: Vec<u32> = reference.words.iter().take(5).copied().collect();
    let sure: Vec<f64> = reference.sure.iter().take(5).copied().collect();
    let cut = "the reference check failed at place 5 of what the reader writes";
    assert_eq!(refused(ReadingReference { words, sure, ..reference.clone() }).as_deref(), Some(cut));
    Ok(())
}

#[test]
fn packing_the_same_reader_again_gives_the_same_package() -> Tested {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    published(&source)?;
    let runtime = sift_testkit::runtime::shared()?;
    let first = sift_infer::pack::pack(&source, &kept.path().join("packed"), 1, runtime)?;
    let again = sift_infer::pack::pack(&source, &kept.path().join("packed"), 1, runtime)?;
    assert_eq!(first.path, again.path);
    assert_eq!(opened_reader(&again.path)?.name().to_string().len(), 64);
    let elsewhere = sift_infer::pack::pack(&source, &kept.path().join("other"), 1, runtime)?;
    assert_eq!(elsewhere.path.file_name(), first.path.file_name());
    Ok(())
}

fn packed_by_the_program(
    source: &std::path::Path,
    target: &std::path::Path,
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("pack");
    Ok(command.arg("--from").arg(source).arg("--to").arg(target).output()?)
}

#[test]
fn the_pack_command_packs_a_reader_without_a_width_and_tells_an_embedding_model_the_widths_it_offers() -> Tested {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    published(&source)?;
    let ran = packed_by_the_program(&source, &kept.path().join("packed"))?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let printed = String::from_utf8_lossy(&ran.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.get(1), Some(&"reference check: passed"));
    let package = opened_reader(&PathBuf::from(lines.first().ok_or("the path line")?))?;
    assert_eq!(package.reference().words.len(), REFERENCE_WORDS);
    let embedding = kept.path().join("embedding");
    write(&embedding, TinyModel::Qwen3)?;
    let refused = packed_by_the_program(&embedding, &kept.path().join("packed"))?;
    assert_eq!(refused.status.code(), Some(1));
    let said = "sift-model: a package of this model keeps between 1 and 16 dimensions: name how many it shall keep\n";
    assert_eq!(String::from_utf8_lossy(&refused.stderr), said);
    Ok(())
}

#[test]
fn the_engine_route_without_its_libraries_says_that_the_runtime_lacks_it() -> Tested {
    let bench = bench()?;
    let files = ReaderFiles { route: ReaderRoute::Engine, ..processor_files(&bench.half) };
    let runtime = sift_testkit::runtime::shared()?;
    let sizes = DecodingSizes { layers: READER_LAYERS, room: 8, prompt_rows: 8, shapes: Shapes::Exact };
    let said = Decoding::open(runtime, &files, sizes).err().map(|fault| fault.to_string());
    assert_eq!(said.as_deref(), Some("the runtime failed: TensorRT execution provider is not enabled in this build."));
    Ok(())
}
