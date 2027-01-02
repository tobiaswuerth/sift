use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::line_reader::{LinesReader, MOST_BATCH_WIDTH, line_runs};
use sift_infer::lines::region_texts::RegionText;
use sift_infer::pack::pack;
use sift_infer::page_regions::PageRegion;
use sift_infer::patches::Raster;
use sift_infer::rounding::Shapes;
use sift_infer::session::lining::{LineNetworks, Lining, PictureFed};
use sift_infer::session::opening::ReaderRoute;
use sift_model::lines_package::LinesPackage;
use sift_model::package::Trust;
use sift_model::protobuf::fields;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_lines::{
    LINE_REACH, LinePut, TINY_CLASSES, TINY_LETTERS, TONES_A_CLASS, lined_page, publish_lines,
};

use crate::Tested;

const TALL: usize = 1024;
const WIDE: usize = 768;
pub(crate) const SMALL_REACH: f32 = 2.5;
const BLIND_REACH: f32 = 2.0;

pub(crate) struct LinesBench {
    pub(crate) package: LinesPackage,
    pub(crate) kept: tempfile::TempDir,
}

fn opened_lines(folder: &Path, trust: Trust<'_>) -> Result<LinesPackage, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    Ok(LinesPackage::open(&Disk::from(Arc::clone(&clock)), folder, trust, deadline)?)
}

pub(crate) fn lines_bench() -> Result<LinesBench, Box<dyn std::error::Error>> {
    lines_bench_of(LINE_REACH)
}

pub(crate) fn lines_bench_of(reach: f32) -> Result<LinesBench, Box<dyn std::error::Error>> {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    publish_lines(&source, reach)?;
    let packed = sift_infer::pack::pack(&source, &kept.path().join("packed"), 0, sift_testkit::runtime::shared()?)?;
    Ok(LinesBench { package: opened_lines(&packed.path, Trust::Contents)?, kept })
}

impl LinesBench {
    pub(crate) fn folder(&self) -> PathBuf {
        self.package.pieces().detector.with_file_name("")
    }

    pub(crate) fn reader(&self) -> Result<LinesReader, Box<dyn std::error::Error>> {
        Ok(LinesReader::of(sift_testkit::runtime::shared()?, &self.package)?)
    }
}

const fn region([left, top, right, bottom]: [f32; 4], rank: usize) -> PageRegion {
    PageRegion { kind: 0, sure: 0.9, corners: [left, top, right, top, right, bottom, left, bottom], rank }
}

struct GraphHeld {
    nodes: Vec<Vec<u8>>,
    others: Vec<Vec<u8>>,
    outputs: Vec<String>,
}

fn graph_held(bytes: &[u8]) -> Result<GraphHeld, Box<dyn std::error::Error>> {
    let within = |message: &[u8], number: u32| -> Option<Vec<Vec<u8>>> {
        Some(fields(message)?.into_iter().filter(|field| field.is(number)).map(|field| field.body.to_vec()).collect())
    };
    let graph = within(bytes, 7).ok_or("a torn model")?.concat();
    let outputs = within(&graph, 12).ok_or("a torn graph")?;
    let name = |output: &Vec<u8>| within(output, 1).map(|name| String::from_utf8_lossy(&name.concat()).into_owned());
    let beside = fields(&graph).ok_or("a torn graph")?;
    let others = beside.iter().filter(|field| !field.is(1) && !field.is(12)).map(|field| field.whole.to_vec());
    Ok(GraphHeld {
        nodes: within(&graph, 1).ok_or("a torn graph")?,
        others: others.collect(),
        outputs: outputs.iter().filter_map(name).collect(),
    })
}

#[test]
fn a_packed_line_model_holds_the_published_graphs_node_for_node_and_gives_only_what_is_read() -> Tested {
    let bench = lines_bench()?;
    let published = |name: &str| graph_held(&fs::read(bench.kept.path().join("published/onnx").join(name))?);
    let pieces = bench.package.pieces();
    let (detector, given) = (graph_held(&fs::read(&pieces.detector)?)?, published("det.onnx")?);
    assert_eq!((&detector.nodes, &detector.others), (&given.nodes, &given.others));
    assert_eq!((detector.outputs, given.outputs.len()), (vec!["seg".to_owned(), "dist".to_owned()], 3));
    let (recogniser, told) = (graph_held(&fs::read(&pieces.recogniser)?)?, published("rec.onnx")?);
    assert_eq!((recogniser.nodes.get(..told.nodes.len()), &recogniser.others), (Some(&told.nodes[..]), &told.others));
    assert_eq!((recogniser.nodes.len() - told.nodes.len(), told.outputs), (3, vec!["lg".to_owned(), "ln".to_owned()]));
    assert_eq!(recogniser.outputs, ["chosen", "sure"]);
    assert_eq!(bench.package.letters(), TINY_LETTERS);
    let recipe = bench.package.recipe();
    assert_eq!((recipe.strip, usize::try_from(recipe.classes)?), (64, TINY_CLASSES));
    Ok(())
}

#[test]
fn a_published_line_model_whose_networks_do_not_fit_is_not_packed_and_told_why() -> Tested {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    publish_lines(&source, LINE_REACH)?;
    let graphs = source.join("onnx");
    let refused = |file: &str, bytes: &[u8]| -> Result<String, Box<dyn std::error::Error>> {
        let whole = fs::read(graphs.join(file))?;
        fs::write(graphs.join(file), bytes)?;
        let packed = pack(&source, &kept.path().join("packed"), 1, sift_testkit::runtime::shared()?);
        fs::write(graphs.join(file), whole)?;
        Ok(packed.err().map_or_else(String::new, |fault| fault.to_string()))
    };
    let detector = fs::read(graphs.join("det.onnx"))?;
    let recogniser = fs::read(graphs.join("rec.onnx"))?;
    let mut torn = detector.clone();
    torn.pop();
    let fewer = "{\"other\":[],\"base\":[\"a\"]}";
    let cases: [(&str, &[u8], &str); 5] = [
        ("det.onnx", &torn, "`detector.onnx` cannot be used, as it is no network that sift"),
        ("det.onnx", b"", "`detector.onnx` cannot be used, as it is no network that sift"),
        ("rec.onnx", &detector, "`recogniser.onnx` cannot be used, as it gives no output `lg`: use another release"),
        ("det.onnx", &recogniser, "`detector.onnx` cannot be used, as it gives no output `seg`: use another release"),
        ("vocabs.json", fewer.as_bytes(), "as it tells 8 classes apart, where the model's letters make 3"),
    ];
    for (file, bytes, what) in cases {
        let said = refused(file, bytes)?;
        assert!(said.contains(what), "{file}: {said}");
    }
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
    let made = bench.reader()?.page(&page)?.placed(&regions);
    let said = |region: usize, text: &str| RegionText { region: Some(region), text: text.to_owned() };
    assert_eq!(made, [said(1, "ab\ncab d"), said(0, "d-a")]);
    Ok(())
}

pub(crate) fn exchanged(
    bench: &LinesBench,
    file: &str,
    from: &str,
    to: &str,
) -> Result<LinesPackage, Box<dyn std::error::Error>> {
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
        let read = lines_bench_of(reach)?.reader()?.page(&page)?.placed(&whole);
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
    let read = bench.reader()?.page(&page)?.placed(&halves);
    let staffed = sift_testkit::runtime::shared()?.staffed(5);
    assert_eq!(LinesReader::of(&staffed, &bench.package)?.page(&page)?.placed(&halves), read);
    let column = |from: usize| (from..from + 38).map(numbered).collect::<Vec<&str>>().join("\n");
    let said: Vec<&str> = read.iter().map(|region| region.text.as_str()).collect();
    assert_eq!(said, [column(0), column(38)]);
    Ok(())
}

#[test]
fn lines_are_read_in_runs_of_at_most_sixteen_whose_widths_together_fit_the_engine() {
    let run = |places: std::ops::Range<usize>| places.collect::<Vec<usize>>();
    assert_eq!(line_runs(&[], Shapes::Exact), Vec::<Vec<usize>>::new());
    assert_eq!(line_runs(&[101; 40], Shapes::Exact), [run(0..16), run(16..32), run(32..40)]);
    let mut mixed = vec![4_000];
    mixed.extend([90; 17]);
    mixed.extend([5_000, 8_192, 4_096, 4_097]);
    assert_eq!(line_runs(&mixed, Shapes::Exact), [run(1..17), vec![17, 0], vec![20], vec![21], vec![18], vec![19]]);
    let halves = line_runs(&[512; 33], Shapes::Exact);
    assert_eq!(halves, [run(0..16), run(16..32), run(32..33)]);
    assert_eq!(line_runs(&[513; 32], Shapes::Exact).len(), 3);
}

#[test]
fn lines_on_the_ladder_are_put_in_runs_that_fit_the_engine_once_they_are_filled_up() {
    let lengths = |widths: &[usize]| line_runs(widths, Shapes::Laddered).iter().map(Vec::len).collect::<Vec<_>>();
    assert_eq!(lengths(&[900; 9]), [8, 1]);
    assert_eq!(lengths(&[513; 32]), [8; 4]);
    assert_eq!(lengths(&[512; 33]), [16, 16, 1]);
    assert_eq!(lengths(&[8_192, 4_096, 4_096, 4_097]), [2, 1, 1]);
}

#[test]
fn every_run_of_drawn_lines_holds_each_line_once_and_fits_the_engine_as_it_is_sent() -> Tested {
    let mut seeded = Seeded::new(802);
    for _ in 0..200 {
        let count = usize::try_from(seeded.below(90))?;
        let narrow = 1_u64 << seeded.below(14);
        let widths: Vec<usize> =
            (0..count).map(|_| usize::try_from(4 + seeded.below(narrow.min(8_189)))).collect::<Result<_, _>>()?;
        for shapes in [Shapes::Exact, Shapes::Laddered] {
            let runs = line_runs(&widths, shapes);
            for run in &runs {
                let widest = run.iter().filter_map(|place| widths.get(*place)).max().copied().unwrap_or(0);
                let (rows, width) = (shapes.rows(run.len()), shapes.tokens(widest));
                assert!(rows <= 16 && width <= 8_192, "{shapes:?}: {rows} of {width}");
                assert!(rows * width <= MOST_BATCH_WIDTH, "{shapes:?}: {rows} of {width}");
            }
            let mut places = runs.concat();
            places.sort_unstable();
            assert_eq!(places, (0..count).collect::<Vec<_>>());
        }
    }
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
    publish_lines(kept.path(), BLIND_REACH)?;
    let packed = sift_infer::pack::pack(kept.path(), &kept.path().join("packed"), 0, sift_testkit::runtime::shared()?);
    let said = "the package file `reference.json` cannot be used, as it holds no line, since the networks read \
                nothing of the one that sift draws: build the package again with the packer";
    assert_eq!(packed.err().map(|fault| fault.to_string()).as_deref(), Some(said));
    Ok(())
}

#[test]
fn a_package_of_before_whose_recogniser_gives_every_number_is_refused_and_not_misread() -> Tested {
    let bench = lines_bench()?;
    fs::write(&bench.package.pieces().recogniser, fs::read(bench.kept.path().join("published/onnx/rec.onnx"))?)?;
    let read = LinesReader::of(sift_testkit::runtime::shared()?, &bench.package)?.checked(&bench.package);
    let said = read.err().map_or_else(String::new, |breakdown| breakdown.to_string());
    assert!(said.ends_with("as one that this version packs does: pack the line model anew"), "{said}");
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
    fs::write(bench.package.pieces().detector.with_file_name("letters.json"), "[\"a\",\"b\",\"c\",\" \",\"-\"]")?;
    let fewer = exchanged(&bench, "package.json", "\"classes\":8", "\"classes\":7")?;
    let read = LinesReader::of(sift_testkit::runtime::shared()?, &fewer)?.checked(&fewer);
    let odd =
        "the graph answered a shape sift cannot read: the recogniser chose the class 7, where its package names 7";
    assert_eq!(read.err().map(|breakdown| breakdown.to_string()).as_deref(), Some(odd));
    Ok(())
}
