use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::Hashing;
use sift_core::page::PageTask;
use sift_core::time::{Clock, Deadline};
use sift_infer::describer::{describing_parts, describing_reader};
use sift_infer::lines::described::described_text;
use sift_infer::outlines::PageOutliner;
use sift_infer::patches::Raster;
use sift_infer::prompting::ReadingAsk;
use sift_infer::reader_files::processor_files;
use sift_infer::reading::PageLoop;
use sift_infer::regions::{ReaderBatching, RegionReader, reading_parts, seated};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_model::describing_package::DescribingPackage;
use sift_model::package::Device;
use sift_model::reading_package::ReadingReference;
use sift_model::tokens::Tokens;
use sift_proto::message::Message;
use sift_proto::page::Picture;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;

use crate::Tested;
use crate::binary::{hello, run};
use crate::describing_model::{DescriberBench, describer_bench};
use crate::line_scans::{LinedModels, drawn_beside_noise};
use crate::page_scans::{Alone, Models, PageBack, RIBBON, SIZES, noise, page, page_of, read_through, span, text_of};

const LABELS: [&str; 3] = ["image", "table", "text"];
const DESCRIBED: usize = 9;
const MARKED: &str = "![image](1,2,3,";
const UNPROVEN: &str = "sift-model: the reference check failed at place 0 of what the reader writes\n";
const NO_DESCRIBER: &str = "sift-model: the folder given as --describer holds no package of a describing model\n";

fn describer(bench: &DescriberBench) -> Result<RegionReader, Box<dyn std::error::Error>> {
    let runtime = sift_testkit::runtime::shared()?;
    Ok(describing_reader(runtime, &bench.package, Device::Cpu, ReaderBatching::whole(8))?.bounded(DESCRIBED))
}

#[test]
fn a_page_s_pictures_are_described_at_their_places_and_its_text_is_read_as_before() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let pages = [page(1)?, page(2)?, page(3)?];
    let labels = LABELS.map(str::to_owned).to_vec();
    let scans = ScanReader::new(models.outliner()?, models.reader()?, labels, SIZES).described(describer(&bench)?, 2);
    let seen = read_through(scans, &pages, SIZES.places)?;
    let (mut outliner, mut reader, mut picturing) =
        (models.outliner()?, models.reader()?.bounded(6), describer(&bench)?);
    let (mut pictures, mut read) = (0_usize, 0_usize);
    for (id, picture) in (1_u64..).zip(&pages) {
        let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
        let found = outliner.regions(&[Raster { height, width, pixels: picture.pixels() }])?;
        let mut wanted = Vec::new();
        for region in found.iter().flatten() {
            let shown = LABELS.get(region.kind) == Some(&"image");
            let (by, most) = if shown { (&mut picturing, DESCRIBED) } else { (&mut reader, 6) };
            let back = Alone { reader: by, page: picture, labels: LABELS, most }.asked(region, ReadingAsk::Text)?;
            pictures = pictures.saturating_add(usize::from(shown && !back.text.is_empty()));
            read = read.saturating_add(usize::from(!shown && !back.text.is_empty()));
            wanted.push(back);
        }
        assert_eq!(text_of(&seen, id), Some(page_of(wanted)), "page {id}");
    }
    assert_eq!([pictures, read], [6, 12]);
    let undescribed = models.scanned(&pages, LABELS)?;
    let plain: Vec<PageBack> = (1_u64..=3).filter_map(|id| text_of(&undescribed, id)).collect();
    let described: Vec<PageBack> = (1_u64..=3).filter_map(|id| text_of(&seen, id)).collect();
    assert!(plain.iter().zip(&described).all(|(plain, described)| plain.text.len() < described.text.len()));
    Ok(())
}

#[test]
fn the_worker_program_takes_a_describing_model_on_the_processor_and_names_it_among_its_parts() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let [reader, layout] = models.folders();
    let decoder = bench.package.files(Device::Cpu).decoder;
    let folder = decoder.parent().and_then(Path::parent).ok_or("the describer's package has no folder")?;
    let (beside, pictures) = (layout.to_string_lossy().into_owned(), folder.to_string_lossy().into_owned());
    let with = run(&reader, &["--layout", &beside, "--describer", &pictures, "--threads", "2"], &[hello("")])?;
    let mut hashing = Hashing::default();
    for name in models.names().into_iter().chain([bench.package.name()]) {
        hashing.add(name.bytes());
    }
    let Some(Message::Ready(ready)) = with.messages.first() else { return Err(with.errors.into()) };
    assert_eq!((with.code, ready.weights), (Some(0), hashing.done()));
    assert_eq!(ready.device, "cpu (threads: 2), with a describing model");
    let other = run(&reader, &["--layout", &beside, "--describer", &beside], &[hello("")])?;
    assert_eq!((other.code, other.errors.as_str()), (Some(1), NO_DESCRIBER));
    let engines = run(&reader, &["--layout", &beside, "--describer", &pictures, "--device", "tensorrt"], &[hello("")])?;
    let nowhere = format!(
        "sift-model: no engine lies under {}: `sift reader FOLDER` builds the engines of a reading folder, `sift-model engine` that of one package\n",
        folder.join("engines").display()
    );
    assert_eq!((engines.code, engines.errors), (Some(1), nowhere));
    Ok(())
}

#[test]
fn a_picture_on_a_page_read_by_its_lines_gets_its_description_below_its_mark() -> Tested {
    let (lined, bench) = (LinedModels::new()?, describer_bench()?);
    let labels = ["image", "text", "image"];
    let pages = [page(1)?];
    let plain = lined.scanned_with(&pages, labels, None)?;
    let described = lined.scanned_with(&pages, labels, Some(describer(&bench)?))?;
    let [Some(plain), Some(described)] = [plain.first(), described.first()] else { return Err("no page".into()) };
    let runtime = sift_testkit::runtime::shared()?;
    let mut outliner = PageOutliner::of(runtime, &lined.layout.package, Device::Cpu)?;
    let picture = pages.first().ok_or("no page")?;
    let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
    let found = outliner.regions(&[Raster { height, width, pixels: picture.pixels() }])?;
    let mut picturing = describer(&bench)?;
    let mut descriptions = 0_usize;
    for region in found.iter().flatten().filter(|region| region.kind != 1) {
        let mut alone = Alone { reader: &mut picturing, page: picture, labels, most: DESCRIBED };
        let told = alone.asked(region, ReadingAsk::Text)?.text;
        if told.trim().is_empty() {
            continue;
        }
        let below = format!("![]()\n\n{}", told.trim_end());
        assert!(described.contains(&below), "{below:?} is not in {described:?}");
        assert!(!plain.contains(told.trim_end()), "{told:?} is in {plain:?}");
        descriptions = descriptions.saturating_add(1);
    }
    assert_eq!(descriptions, 4);
    assert_eq!(plain.matches("![]()").count(), described.matches("![]()").count());
    Ok(())
}

#[test]
fn a_region_the_model_is_silent_about_keeps_what_its_lines_said() -> Tested {
    let (lined, bench) = (LinedModels::new()?, describer_bench()?);
    let labels = ["image", "text", "image"];
    let pages = [drawn_beside_noise()?];
    let plain = lined.scanned_with(&pages, labels, None)?;
    let described = lined.scanned_with(&pages, labels, Some(describer(&bench)?))?;
    assert_eq!(described, plain);
    let kept = plain.first().is_some_and(|text| text.contains("![]()\n\ncab d\ndab"));
    assert!(kept, "{plain:?}");
    Ok(())
}

#[test]
fn a_page_taken_back_while_its_pictures_wait_leaves_no_description_in_the_page_after_it() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let labels = LABELS.map(str::to_owned).to_vec();
    let pages = [page(5)?, page(6)?, page(7)?];
    let mut alone = Vec::new();
    for picture in &pages {
        let scans = ScanReader::new(models.outliner()?, models.reader()?, labels.clone(), SIZES);
        let seen = read_through(scans.described(describer(&bench)?, 1), std::slice::from_ref(picture), SIZES.places)?;
        alone.push(text_of(&seen, 1));
    }
    let slow = ReaderBatching { room: 2, ..ReaderBatching::whole(8) };
    let runtime = sift_testkit::runtime::shared()?;
    let picturing = describing_reader(runtime, &bench.package, Device::Cpu, slow)?.bounded(DESCRIBED);
    let sizes = ScanSizes { rows: 1, ..SIZES };
    let mut scans = ScanReader::new(models.outliner()?, models.reader()?, labels, sizes).described(picturing, 1);
    let mut desk = PageLoop::new(sizes.places, 64);
    for (id, picture) in (1_u64..).zip(pages.iter().take(2)) {
        assert!(desk.take(id, PageTask::Page, picture.clone()), "page {id} finds no place to wait");
    }
    let mut seen = desk.turn(&mut scans).map_err(|unread| unread.error)?;
    assert_eq!((seen.len(), desk.take_back(1, &mut scans)), (0, true));
    assert!(desk.take(3, PageTask::Page, page(7)?), "the place taken back is free again");
    for _ in 0..256 {
        seen.extend(desk.turn(&mut scans).map_err(|unread| unread.error)?);
        if desk.idle() {
            break;
        }
    }
    let read = [1, 2, 3].map(|id| text_of(&seen, id));
    let mut wanted = alone.into_iter();
    assert_eq!(read, [None, wanted.nth(1).flatten(), wanted.next().flatten()]);
    Ok(())
}

fn led(
    bench: &DescriberBench,
    outliner: PageOutliner,
    labels: [&str; 3],
    page: &Picture,
) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    led_by(describer(bench)?, outliner, page, |kind| labels.get(kind) == Some(&"image"))
}

fn led_by(
    mut by: RegionReader,
    mut outliner: PageOutliner,
    page: &Picture,
    wanted: impl Fn(usize) -> bool,
) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let (height, width) = (usize::try_from(page.height())?, usize::try_from(page.width())?);
    let found = outliner.regions(&[Raster { height, width, pixels: page.pixels() }])?;
    let mut first = Vec::new();
    for region in found.iter().flatten().filter(|region| wanted(region.kind)) {
        let mut alone = Alone { reader: &mut by, page, labels: LABELS, most: DESCRIBED };
        first.extend(alone.asked(region, ReadingAsk::Text)?.text.split_whitespace().next().map(str::to_owned));
    }
    first.sort();
    first.dedup();
    Ok(first)
}

fn marked(tokenizer: &[u8], led: &[String], most: u32) -> Result<Tokens, Box<dyn std::error::Error>> {
    let mark = |told: String, (side, word): (usize, &String)| {
        told.replace(&format!("\"{word}\":"), &format!("\"{MARKED}{side})\":"))
    };
    let told = led.iter().enumerate().fold(String::from_utf8_lossy(tokenizer).into_owned(), mark);
    Ok(Tokens::load(told.as_bytes(), most)?)
}

fn marking(bench: &DescriberBench, led: &[String]) -> Result<RegionReader, Box<dyn std::error::Error>> {
    let mut parts = describing_parts(&bench.package, ReaderBatching::whole(8))?;
    parts.tokens = marked(bench.package.tokenizer(), led, bench.package.recipe().most_words)?;
    let files = bench.package.files(Device::Cpu);
    let runtime = sift_testkit::runtime::shared()?;
    Ok(seated(runtime, &processor_files(&files), parts)?.bounded(DESCRIBED))
}

fn marking_reader(models: &Models, led: &[String]) -> Result<RegionReader, Box<dyn std::error::Error>> {
    let package = &models.reading.package;
    let mut parts = reading_parts(package, ReaderBatching::whole(8))?;
    parts.tokens = marked(package.tokenizer(), led, package.recipe().most_words)?;
    let runtime = sift_testkit::runtime::shared()?;
    Ok(seated(runtime, &processor_files(&package.files(Device::Cpu)), parts)?)
}

fn ruled(back: PageBack) -> PageBack {
    let Some(written) = back.text.strip_suffix("\n\n") else { return back };
    PageBack { text: format!("{}\n\n", described_text(written)), end: back.end }
}

#[test]
fn what_a_describer_writes_in_blocks_stands_in_a_page_by_the_rule_for_them() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let pages = [page(1)?];
    let picture = pages.first().ok_or("no page")?;
    let led = led(&bench, models.outliner()?, LABELS, picture)?;
    let labels = LABELS.map(str::to_owned).to_vec();
    let scans =
        ScanReader::new(models.outliner()?, models.reader()?, labels, SIZES).described(marking(&bench, &led)?, 2);
    let seen = read_through(scans, &pages, SIZES.places)?;
    let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
    let found = models.outliner()?.regions(&[Raster { height, width, pixels: picture.pixels() }])?;
    let (mut reader, mut picturing) = (models.reader()?.bounded(6), marking(&bench, &led)?);
    let (mut wanted, mut marked) = (Vec::new(), 0_usize);
    for region in found.iter().flatten() {
        let shown = LABELS.get(region.kind) == Some(&"image");
        let (by, most) = if shown { (&mut picturing, DESCRIBED) } else { (&mut reader, 6) };
        let back = Alone { reader: by, page: picture, labels: LABELS, most }.asked(region, ReadingAsk::Text)?;
        marked = marked.saturating_add(usize::from(shown && back.text.starts_with(MARKED)));
        wanted.push(if shown { ruled(back) } else { back });
    }
    let page = text_of(&seen, 1).ok_or("no page came back")?;
    assert_eq!(page, page_of(wanted));
    assert_eq!((marked, page.text.contains(MARKED)), (2, false));
    Ok(())
}

#[test]
fn on_a_page_read_by_its_lines_the_rule_is_applied_once_to_what_the_describer_wrote() -> Tested {
    let (lined, bench) = (LinedModels::new()?, describer_bench()?);
    let labels = ["image", "text", "image"];
    let pages = [page(1)?];
    let picture = pages.first().ok_or("no page")?;
    let runtime = sift_testkit::runtime::shared()?;
    let outliner = || PageOutliner::of(runtime, &lined.layout.package, Device::Cpu);
    let led = led(&bench, outliner()?, labels, picture)?;
    let described = lined.scanned_with(&pages, labels, Some(marking(&bench, &led)?))?;
    let text = described.first().ok_or("no page came back")?;
    let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
    let found = outliner()?.regions(&[Raster { height, width, pixels: picture.pixels() }])?;
    let mut picturing = marking(&bench, &led)?;
    let mut ruled = 0_usize;
    for region in found.iter().flatten().filter(|region| region.kind != 1) {
        let mut alone = Alone { reader: &mut picturing, page: picture, labels, most: DESCRIBED };
        let back = alone.asked(region, ReadingAsk::Text)?;
        let marked = back.text.strip_suffix("\n\n").filter(|written| written.starts_with(MARKED));
        let Some(told) = marked.map(described_text).filter(|told| !told.is_empty()) else { continue };
        assert!(text.contains(&told), "{told:?} is not in {text:?}");
        ruled = ruled.saturating_add(1);
    }
    assert_eq!((ruled, text.matches("![]()").count()), (2, 4));
    Ok(())
}

#[test]
fn a_picture_too_thin_for_the_describer_is_left_out_though_the_reader_s_bounds_would_take_it() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let (labels, thin) = (["image"; 3], noise(9, RIBBON)?);
    let (wide, tall) = (usize::try_from(thin.width())?, usize::try_from(thin.height())?);
    let found = models.outliner()?.regions(&[Raster { height: tall, width: wide, pixels: thin.pixels() }])?;
    let (reader, mut picturing) = (models.reader()?, describer(&bench)?);
    let (mut wanted, mut left_out) = (Vec::new(), 0_usize);
    for region in found.iter().flatten() {
        let ([left, right], [top, bottom]) = (span(&region.corners, 0, wide), span(&region.corners, 1, tall));
        let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
        let by_the_reader_alone = height >= 4 && reader.takes(height, width) && !picturing.takes(height, width);
        left_out = left_out.saturating_add(usize::from(by_the_reader_alone));
        let mut alone = Alone { reader: &mut picturing, page: &thin, labels, most: DESCRIBED };
        wanted.push(alone.asked(region, ReadingAsk::Text)?);
    }
    let named = labels.map(str::to_owned).to_vec();
    let scans = ScanReader::new(models.outliner()?, models.reader()?, named, SIZES).described(describer(&bench)?, 2);
    let seen = read_through(scans, std::slice::from_ref(&thin), SIZES.places)?;
    assert_eq!(text_of(&seen, 1), Some(page_of(wanted)));
    assert_eq!(left_out, 2);
    Ok(())
}

#[test]
fn a_describing_model_whose_reference_is_not_what_it_writes_is_refused_by_the_worker_at_load() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let [reader, layout] = models.folders();
    let decoder = bench.package.files(Device::Cpu).decoder;
    let folder = decoder.parent().and_then(Path::parent).ok_or("the describer's package has no folder")?;
    let stored = bench.package.reference();
    let (words, sure) = (stored.words.iter().rev().copied().collect(), vec![1.0; stored.sure.len()]);
    let untrue = ReadingReference { height: stored.height, width: stored.width, words, sure };
    assert_ne!(untrue.words.first(), stored.words.first());
    fs::write(folder.join("reference.json"), untrue.text())?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    let named = DescribingPackage::identity(&Disk::from(clock), folder, deadline)?.to_string();
    let renamed = folder.with_file_name(named);
    fs::rename(folder, &renamed)?;
    let (beside, pictures) = (layout.to_string_lossy().into_owned(), renamed.to_string_lossy().into_owned());
    let refused = run(&reader, &["--layout", &beside, "--describer", &pictures, "--threads", "2"], &[hello("")])?;
    assert_eq!((refused.code, refused.errors.as_str()), (Some(1), UNPROVEN));
    Ok(())
}

fn turns(scans: ScanReader, page: &Picture) -> Result<usize, Box<dyn std::error::Error>> {
    let (mut scans, mut desk) = (scans, PageLoop::new(SIZES.places, 64));
    assert!(desk.take(1, PageTask::Page, page.clone()), "the page finds no place to wait");
    for turn in 1..=64_usize {
        desk.turn(&mut scans).map_err(|unread| unread.error)?;
        if desk.idle() {
            return Ok(turn);
        }
    }
    Err("the page never ended".into())
}

#[test]
fn a_describer_with_two_seats_needs_fewer_turns_for_a_page_s_pictures_than_one_with_one() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let picture = page(1)?;
    let mut needed = Vec::new();
    for seats in [1_usize, 2] {
        let labels = LABELS.map(str::to_owned).to_vec();
        let scans = ScanReader::new(models.outliner()?, models.reader()?, labels, SIZES);
        needed.push(turns(scans.described(describer(&bench)?, seats), &picture)?);
    }
    assert_eq!(needed, [3, 2]);
    Ok(())
}

#[test]
fn what_the_reader_writes_is_kept_as_it_wrote_it_also_where_it_looks_like_a_block_of_the_describer() -> Tested {
    let (models, bench) = (Models::new()?, describer_bench()?);
    let pages = [page(1)?];
    let picture = pages.first().ok_or("no page")?;
    let read = |kind: usize| LABELS.get(kind) != Some(&"image");
    let led = led_by(models.reader()?.bounded(6), models.outliner()?, picture, read)?;
    let labels = LABELS.map(str::to_owned).to_vec();
    let scans = ScanReader::new(models.outliner()?, marking_reader(&models, &led)?, labels, SIZES);
    let seen = read_through(scans.described(describer(&bench)?, 2), &pages, SIZES.places)?;
    let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
    let found = models.outliner()?.regions(&[Raster { height, width, pixels: picture.pixels() }])?;
    let (mut reader, mut picturing) = (marking_reader(&models, &led)?.bounded(6), describer(&bench)?);
    let (mut wanted, mut marked) = (Vec::new(), 0_usize);
    for region in found.iter().flatten() {
        let shown = LABELS.get(region.kind) == Some(&"image");
        let (by, most) = if shown { (&mut picturing, DESCRIBED) } else { (&mut reader, 6) };
        let back = Alone { reader: by, page: picture, labels: LABELS, most }.asked(region, ReadingAsk::Text)?;
        marked = marked.saturating_add(usize::from(!shown && back.text.starts_with(MARKED)));
        wanted.push(if shown { ruled(back) } else { back });
    }
    let page = text_of(&seen, 1).ok_or("no page came back")?;
    assert_eq!(page, page_of(wanted));
    assert_eq!((marked, page.text.contains(MARKED)), (2, true));
    Ok(())
}
