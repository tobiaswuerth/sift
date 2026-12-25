use std::path::Path;

use sift_core::hash::Hashing;
use sift_core::page::PageTask;
use sift_infer::describer::describing_reader;
use sift_infer::outlines::PageOutliner;
use sift_infer::patches::Raster;
use sift_infer::prompting::ReadingAsk;
use sift_infer::reading::PageLoop;
use sift_infer::regions::{ReaderBatching, RegionReader};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_model::package::Device;
use sift_proto::message::Message;

use crate::Tested;
use crate::binary::{hello, run};
use crate::describing_model::{DescriberBench, describer_bench};
use crate::line_scans::{LinedModels, drawn_beside_noise};
use crate::page_scans::{Alone, Models, PageBack, SIZES, page, page_of, read_through, text_of};

const LABELS: [&str; 3] = ["image", "table", "text"];
const DESCRIBED: usize = 9;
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
    let nowhere = format!("sift-model: no engine context lies under {}\n", folder.join("engines").display());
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
