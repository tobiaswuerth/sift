use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::line_reader::LinesReader;
use sift_infer::lines::region_texts::RegionText;
use sift_infer::page_regions::PageRegion;
use sift_infer::patches::Raster;
use sift_infer::session::decoding::ReaderRoute;
use sift_infer::session::lining::{Lining, PictureFed};
use sift_model::lines_package::LinesPackage;
use sift_model::package::Trust;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::tiny_lines::{
    LINE_REACH, LinePut, TINY_CLASSES, TINY_LETTERS, TONES_A_CLASS, lined_page, published_lines,
};

use crate::Tested;

const TALL: usize = 1024;
const WIDE: usize = 768;
const SMALL_REACH: f32 = 2.5;
const BLIND_REACH: f32 = 2.0;

pub(crate) struct LinesBench {
    pub(crate) package: LinesPackage,
    pub(crate) kept: tempfile::TempDir,
}

fn opened_lines(folder: &Path, trust: Trust) -> Result<LinesPackage, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    Ok(LinesPackage::open(&Disk::from(Arc::clone(&clock)), folder, trust, deadline)?)
}

pub(crate) fn lines_bench() -> Result<LinesBench, Box<dyn std::error::Error>> {
    lines_bench_of(LINE_REACH)
}

fn lines_bench_of(reach: f32) -> Result<LinesBench, Box<dyn std::error::Error>> {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    published_lines(&source, reach)?;
    let packed = sift_infer::pack::pack(&source, &kept.path().join("packed"), 0, sift_testkit::runtime::shared()?)?;
    Ok(LinesBench { package: opened_lines(&packed.path, Trust::Contents)?, kept })
}

impl LinesBench {
    pub(crate) fn reader(&self) -> Result<LinesReader, Box<dyn std::error::Error>> {
        Ok(LinesReader::of(sift_testkit::runtime::shared()?, &self.package)?)
    }
}

const fn region([left, top, right, bottom]: [f32; 4], rank: usize) -> PageRegion {
    PageRegion { kind: 0, sure: 0.9, corners: [left, top, right, top, right, bottom, left, bottom], rank }
}

#[test]
fn a_packed_line_model_holds_the_published_graphs_byte_for_byte_and_its_letters() -> Tested {
    let bench = lines_bench()?;
    let published = |name: &str| fs::read(bench.kept.path().join("published/onnx").join(name));
    let pieces = bench.package.pieces();
    assert_eq!(fs::read(&pieces.detector)?, published("det.onnx")?);
    assert_eq!(fs::read(&pieces.recogniser)?, published("rec.onnx")?);
    assert_eq!(bench.package.letters(), TINY_LETTERS);
    let recipe = bench.package.recipe();
    assert_eq!((recipe.strip, usize::try_from(recipe.classes)?), (64, TINY_CLASSES));
    Ok(())
}

#[test]
fn the_lines_of_a_page_are_read_into_its_regions() -> Tested {
    let bench = lines_bench()?;
    let lines = [
        LinePut { text: "ab", left: 60, top: 100 },
        LinePut { text: "cab d", left: 60, top: 140 },
        LinePut { text: "d-a", left: 400, top: 100 },
    ];
    let pixels = lined_page(TALL, WIDE, &lines);
    let page = Raster { height: TALL, width: WIDE, pixels: &pixels };
    let regions = [region([390.0, 90.0, 700.0, 130.0], 1), region([40.0, 90.0, 300.0, 170.0], 0)];
    let made = bench.reader()?.texts(&page, &regions)?;
    let said = |region: usize, text: &str| RegionText { region: Some(region), text: text.to_owned() };
    assert_eq!(made, [said(1, "ab\ncab d"), said(0, "d-a")]);
    Ok(())
}

fn exchanged(bench: &LinesBench, file: &str, from: &str, to: &str) -> Result<LinesPackage, Box<dyn std::error::Error>> {
    let pieces = bench.package.pieces();
    let path = pieces.detector.with_file_name(file);
    let text = fs::read_to_string(&path)?;
    assert!(text.contains(from), "{file} holds {text}");
    fs::write(&path, text.replace(from, to))?;
    opened_lines(pieces.detector.parent().ok_or("a package without a folder")?, Trust::Name)
}

#[test]
fn a_page_of_small_print_is_looked_at_closer_so_that_lines_that_touch_come_apart() -> Tested {
    let words = ["cab", "a-b", "dab", "bad cab", "d"];
    let drawn: Vec<LinePut<'_>> =
        (0..5).zip(words).map(|(number, text)| LinePut { text, left: 60, top: 101 + 18 * number }).collect();
    let pixels = lined_page(TALL, WIDE, &drawn);
    let page = Raster { height: TALL, width: WIDE, pixels: &pixels };
    let whole = [region([0.0, 0.0, 768.0, 1024.0], 0)];
    let rows = |reach: f32| -> Result<usize, Box<dyn std::error::Error>> {
        let read = lines_bench_of(reach)?.reader()?.texts(&page, &whole)?;
        Ok(read.iter().map(|region| region.text.lines().count()).sum())
    };
    assert_eq!([rows(LINE_REACH)?, rows(SMALL_REACH)?], [1, 5]);
    Ok(())
}

#[test]
fn a_frame_between_two_letters_is_told_with_half_the_confidence() -> Tested {
    let bench = lines_bench()?;
    let mut lining = Lining::open(sift_testkit::runtime::shared()?, &bench.package.pieces(), ReaderRoute::Processor)?;
    let ink: Vec<f32> =
        (0..64).flat_map(|_| [3.0, 4.5, 6.0].map(|class| [class / TONES_A_CLASS; 4])).flatten().collect();
    let read = lining.frames(&PictureFed { height: 64, width: 12, ink: &ink }, &[12], TINY_CLASSES)?;
    let sure: Vec<f32> = read.sure.iter().map(|sure| (sure * 1000.0).round()).collect();
    assert_eq!((read.frames, sure), (3, vec![1000.0, 500.0, 1000.0]));
    assert_eq!([read.classes.first(), read.classes.last()], [Some(&3), Some(&6)]);
    Ok(())
}

#[test]
fn an_engine_of_a_line_model_is_refused_since_it_needs_none() -> Tested {
    let bench = lines_bench()?;
    let folder = bench.package.pieces().detector.with_file_name("");
    let built = sift_infer::pack::engine(&folder, Path::new("no-builder")).err().map(|fault| fault.to_string());
    let said = "a line model runs on the processor and needs no engine: build one for the reader's package and for \
                the layout model's";
    assert_eq!(built.as_deref(), Some(said));
    Ok(())
}

#[test]
fn a_page_with_more_lines_than_one_batch_takes_keeps_every_line_at_its_place() -> Tested {
    let bench = lines_bench()?;
    let words = ["cab", "a-b", "dab", "bad cab", "d"];
    let numbered = |number: usize| words.get(number.rem_euclid(5)).copied().unwrap_or("");
    let line = |number: usize| LinePut {
        text: numbered(number),
        left: 40 + 360 * number.div_euclid(38),
        top: 30 + 26 * number.rem_euclid(38),
    };
    let drawn: Vec<LinePut<'_>> = (0..76).map(line).collect();
    let pixels = lined_page(TALL, WIDE, &drawn);
    let page = Raster { height: TALL, width: WIDE, pixels: &pixels };
    let halves = [region([0.0, 0.0, 380.0, 1024.0], 0), region([380.0, 0.0, 768.0, 1024.0], 1)];
    let read = bench.reader()?.texts(&page, &halves)?;
    let column = |from: usize| (from..from + 38).map(numbered).collect::<Vec<&str>>().join("\n");
    let said: Vec<&str> = read.iter().map(|region| region.text.as_str()).collect();
    assert_eq!(said, [column(0), column(38)]);
    Ok(())
}

#[test]
fn a_line_model_that_reads_its_own_line_otherwise_is_refused() -> Tested {
    let bench = lines_bench()?;
    assert_eq!(bench.package.reference().lines.first().map(String::as_str), Some("dad"));
    let refused = |package: &LinesPackage| -> Result<String, Box<dyn std::error::Error>> {
        let reader = LinesReader::of(sift_testkit::runtime::shared()?, package)?;
        Ok(reader.checked(package).err().map_or_else(String::new, |breakdown| breakdown.to_string()))
    };
    assert_eq!(refused(&bench.package)?, "");
    let said = refused(&exchanged(&bench, "reference.json", "dad", "harbour")?)?;
    let start = "the package file `reference.json` cannot be used, as it states {\"lines\":[\"harbour\",";
    assert!(said.starts_with(start) && said.contains("where its networks read {\"lines\":[\"dad\","), "{said}");
    Ok(())
}

#[test]
fn a_line_model_that_reads_nothing_of_the_drawn_line_is_not_packed() -> Tested {
    let kept = tempfile::tempdir()?;
    published_lines(kept.path(), BLIND_REACH)?;
    let packed = sift_infer::pack::pack(kept.path(), &kept.path().join("packed"), 0, sift_testkit::runtime::shared()?);
    let said = "the package file `reference.json` cannot be used, as it holds no line, since the networks read \
                nothing of the one that sift draws: build the package again with the packer";
    assert_eq!(packed.err().map(|fault| fault.to_string()).as_deref(), Some(said));
    Ok(())
}

#[test]
fn a_line_model_whose_recipe_does_not_fit_its_networks_is_refused() -> Tested {
    let bench = lines_bench()?;
    let higher = exchanged(&bench, "package.json", "\"strip\":64", "\"strip\":48")?;
    let refused =
        LinesReader::of(sift_testkit::runtime::shared()?, &higher).err().map(|breakdown| breakdown.to_string());
    let high = "the graph answered a shape sift cannot read: the recogniser reads lines 48 pixels high, where sift \
                cuts 64";
    assert_eq!(refused.as_deref(), Some(high));
    exchanged(&bench, "package.json", "\"strip\":48", "\"strip\":64")?;
    fs::write(bench.package.pieces().detector.with_file_name("letters.json"), "[\"a\"]")?;
    let fewer = exchanged(&bench, "package.json", "\"classes\":8", "\"classes\":3")?;
    let read = LinesReader::of(sift_testkit::runtime::shared()?, &fewer)?.checked(&fewer);
    let odd = "the graph answered a shape sift cannot read: the recogniser tells 8 classes apart, where its package \
               names 3";
    assert_eq!(read.err().map(|breakdown| breakdown.to_string()).as_deref(), Some(odd));
    Ok(())
}
