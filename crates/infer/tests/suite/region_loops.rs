use sift_core::looping::unlooped;
use sift_core::page::PageEnd;
use sift_infer::patches::Raster;
use sift_infer::reader_files::processor_files;
use sift_infer::regions::{ReaderBatching, RegionReader, reading_parts, seated};
use sift_infer::scans::ScanReader;
use sift_model::package::Device;
use sift_model::tokens::Tokens;

use crate::Tested;
use crate::page_scans::{Alone, Models, PageBack, SIZES, page, read_through, text_of};

const LABELS: [&str; 3] = ["text", "table", "chart"];
const COMES_AGAIN: &str = "again and again ";
const COPIES: usize = 300;

fn repeating(models: &Models, word: &str) -> Result<RegionReader, Box<dyn std::error::Error>> {
    let package = &models.reading.package;
    let told = String::from_utf8_lossy(package.tokenizer()).into_owned();
    let looping = format!("\"{}\":", COMES_AGAIN.repeat(COPIES));
    let mut parts = reading_parts(package, ReaderBatching::whole(8))?;
    parts.tokens =
        Tokens::load(told.replace(&format!("\"{word}\":"), &looping).as_bytes(), package.recipe().most_words)?;
    let runtime = sift_testkit::runtime::shared()?;
    Ok(seated(runtime, &processor_files(&package.files(Device::Cpu)), parts)?)
}

fn regions_alone(
    models: &Models,
    mut reader: RegionReader,
    picture: &sift_proto::page::Picture,
) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
    let found = models.outliner()?.regions(&[Raster { height, width, pixels: picture.pixels() }])?;
    let mut alone = Alone { reader: &mut reader, page: picture, labels: LABELS, most: SIZES.region_words };
    found.iter().flatten().map(|region| alone.read(region).map(|PageBack { text, .. }| text)).collect()
}

#[test]
fn a_region_that_repeats_itself_is_kept_once_and_the_regions_beside_it_whole() -> Tested {
    let models = Models::new()?;
    let pages = [page(1)?];
    let picture = pages.first().ok_or("no page")?;
    let plain = regions_alone(&models, models.reader()?.bounded(SIZES.region_words), picture)?;
    let last_words: Vec<&str> = plain.iter().filter_map(|text| text.split_whitespace().last()).collect();
    let word = last_words.first().copied().ok_or("a region that was read")?;
    let written = regions_alone(&models, repeating(&models, word)?.bounded(SIZES.region_words), picture)?;
    let once = |text: &String| {
        let body = text.trim_end_matches('\n');
        unlooped(body).map_or_else(|| text.clone(), |kept| format!("{kept}\n\n"))
    };
    let wanted: Vec<String> = written.iter().map(once).collect();
    let [looped, whole] =
        [true, false].map(|cut| written.iter().zip(&wanted).filter(|(all, kept)| (all != kept) == cut).count());
    assert!(looped > 0 && whole > 0, "{looped} regions repeat themselves, {whole} do not");
    let labels = LABELS.map(str::to_owned).to_vec();
    let scans = ScanReader::new(models.outliner()?, repeating(&models, word)?, labels, SIZES);
    let seen = read_through(scans, &pages, SIZES.places)?;
    let back = text_of(&seen, 1).ok_or("no page came back")?;
    assert_eq!(back, PageBack { text: wanted.concat(), end: PageEnd::InLoop });
    assert!(back.text.len() < written.concat().len());
    Ok(())
}
