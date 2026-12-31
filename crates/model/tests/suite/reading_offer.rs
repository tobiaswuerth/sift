use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_model::formula::Purpose;
use sift_model::offered::{FilePin, ModelKind, Provided, entry};
use sift_model::package::Trust;
use sift_model::provided::PROVIDED;
use sift_model::reading_folder::ReadingFolder;
use sift_model::reading_offer::{READER_NAME, ReadingOffer};
use sift_model::stored::{StoredPackage, kind_word};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::reading_models::{describer_stub, layout_stub, lines_stub, reader_stub};

use crate::parts::{Rig, Tested, formula, installed, parts};
use crate::reading_folder::Lying;

const HASHES: [&str; 4] = [
    "1111111111111111111111111111111111111111111111111111111111111111",
    "2222222222222222222222222222222222222222222222222222222222222222",
    "3333333333333333333333333333333333333333333333333333333333333333",
    "4444444444444444444444444444444444444444444444444444444444444444",
];
const PAGE_KINDS: [ModelKind; 4] = [ModelKind::Reading, ModelKind::Layout, ModelKind::Lines, ModelKind::Describing];

fn within() -> Deadline {
    Deadline::within(&Still::default(), Duration::from_secs(60))
}

const fn provided(kind: ModelKind, hash: &'static str) -> Provided {
    let files = &[FilePin { name: "package.json", length: 10, hash: HASHES[0] }];
    let revision = "0123456789abcdef0123456789abcdef01234567";
    Provided { name: kind_word(kind), kind, hash, repository: "example/one", revision, licence: "MIT", files }
}

fn stubs(files: &dyn Files, folder: &Path) -> Result<[PathBuf; 4], Box<dyn std::error::Error>> {
    let reader = reader_stub(files, folder, "one")?;
    let (layout, lines) = (layout_stub(files, folder, "one")?, lines_stub(files, folder, "one")?);
    Ok([reader, layout, lines, describer_stub(files, folder, "one")?])
}

fn leaf(folder: &Path) -> String {
    folder.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

#[test]
fn a_package_of_every_kind_is_opened_by_the_kind_it_states_with_its_name_and_its_files() -> Tested {
    let (files, shelf) = (Lying::new(), Path::new("shelf"));
    let counts = [18, 5, 4, 18];
    for ((kind, folder), count) in PAGE_KINDS.into_iter().zip(stubs(&files, shelf)?).zip(counts) {
        let opened = StoredPackage::open(&files, &folder, Trust::Contents, within())?;
        assert_eq!((opened.kind, opened.name.to_string(), opened.files.len()), (kind, leaf(&folder), count));
        let absent = opened.files.iter().find(|file| files.length(&folder.join(file)).is_err());
        assert_eq!(absent, None, "{kind:?}");
    }
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    let rowed = StoredPackage::open(&rig.memory, &folder, Trust::Contents, rig.deadline())?;
    assert_eq!((rowed.kind, rowed.name.to_string(), rowed.files.len()), (ModelKind::Embedding, leaf(&folder), 6));
    Ok(())
}

#[test]
fn a_folder_that_is_no_package_is_refused_with_what_it_is() -> Tested {
    let files = Lying::new();
    let bare = Path::new("notes");
    let refused = StoredPackage::open(&files, bare, Trust::Name, within()).err();
    assert_eq!(refused, Some(Unfit::Unpacked(bare.to_owned())));
    files.write(&bare.join("package.json"), b"{\"kind\":\"reading\"}")?;
    let unnamed = StoredPackage::open(&files, bare, Trust::Name, within()).err();
    assert_eq!(unnamed, Some(Unfit::Name("notes".to_owned())));
    let strange = Path::new("shelf").join(HASHES[0]);
    files.write(&strange.join("package.json"), b"{\"kind\":\"hearing\"}")?;
    let unknown = StoredPackage::open(&files, &strange, Trust::Name, within()).err();
    assert!(matches!(&unknown, Some(Unfit::Part { file, .. }) if file == "package.json"), "{unknown:?}");
    Ok(())
}

#[test]
fn each_kind_has_one_word_and_the_two_purposes_are_two_of_the_kinds() {
    let words = PAGE_KINDS.map(kind_word);
    assert_eq!(words, ["reading", "layout", "lines", "describing"]);
    let rowed = [Purpose::Embedding, Purpose::Ranking];
    assert_eq!(rowed.map(ModelKind::from), [ModelKind::Embedding, ModelKind::Ranking]);
    assert_eq!(rowed.map(|purpose| kind_word(purpose.into())), rowed.map(Purpose::word));
}

#[test]
fn the_entry_printed_for_a_package_that_reads_pages_names_its_kind_and_every_file_of_it() -> Tested {
    let (files, shelf) = (Lying::new(), Path::new("shelf"));
    let words = ["Reading", "Layout", "Lines", "Describing"];
    for (word, folder) in words.into_iter().zip(stubs(&files, shelf)?) {
        let shown = entry(PROVIDED, &files, &folder, "tiny-1", within())?;
        let mut lines = shown.lines().skip(2);
        assert_eq!(lines.next(), Some(format!("    kind: ModelKind::{word},").as_str()));
        assert_eq!(lines.next(), Some(format!("    hash: \"{}\",", leaf(&folder)).as_str()));
        let opened = StoredPackage::open(&files, &folder, Trust::Name, within())?;
        let pinned: Vec<&str> = shown.lines().filter_map(|line| line.split("FilePin { name: \"").nth(1)).collect();
        let named: Vec<&str> = pinned.iter().filter_map(|line| line.split('"').next()).collect();
        let wanted: Vec<&str> =
            std::iter::once("package.json").chain(opened.files.iter().map(String::as_str)).collect();
        assert_eq!(named, wanted, "{word}");
    }
    Ok(())
}

#[test]
fn a_reading_model_is_offered_where_a_table_holds_both_parts_it_needs_and_takes_along_what_lies_beside() {
    let [reading, layout, lines, describing] = [
        provided(ModelKind::Reading, HASHES[0]),
        provided(ModelKind::Layout, HASHES[1]),
        provided(ModelKind::Lines, HASHES[2]),
        provided(ModelKind::Describing, HASHES[3]),
    ];
    let kinds = |entries: &[Provided]| {
        ReadingOffer::among(entries).map(|offer| offer.parts().iter().map(|part| part.kind).collect::<Vec<_>>())
    };
    assert_eq!(kinds(&[lines, describing, layout, reading]), Some(PAGE_KINDS.to_vec()));
    assert_eq!(kinds(&[layout, reading]), Some(vec![ModelKind::Reading, ModelKind::Layout]));
    for lacking in [vec![reading, lines, describing], vec![layout, lines, describing], Vec::new()] {
        assert_eq!(kinds(&lacking), None);
    }
    let folder = |entries: &[Provided]| ReadingOffer::among(entries).map(|offer| offer.folder());
    let anew = provided(ModelKind::Lines, HASHES[3]);
    assert_eq!(folder(&[reading, layout, lines]), folder(&[lines, layout, reading]));
    assert_ne!(folder(&[reading, layout, lines]), folder(&[reading, layout, anew]));
}

#[test]
fn the_shipped_table_offers_one_reading_model_of_all_four_parts_under_a_name_of_its_own() {
    let offer = ReadingOffer::among(PROVIDED);
    let named = offer.as_ref().map(|offer| offer.parts().iter().map(|part| part.name).collect::<Vec<_>>());
    assert_eq!(named, Some(vec!["paddleocr-vl-1.8", "pp-doclayoutv4", "pleias-ocr", "lightonocr-3-1b"]));
    assert_eq!(READER_NAME, "ocr-1");
    assert!(PROVIDED.iter().all(|entry| entry.name != READER_NAME));
}

#[test]
fn the_folder_of_an_offered_reading_model_bears_the_name_that_its_parts_give_a_folder_of_them() -> Tested {
    let (files, folder) = (Lying::new(), Path::new("reading"));
    let placed = stubs(&files, folder)?;
    let hashes = placed.each_ref().map(|part| &*String::leak(leaf(part)));
    let entries: Vec<Provided> = PAGE_KINDS.into_iter().zip(hashes).map(|(kind, hash)| provided(kind, hash)).collect();
    let offer = ReadingOffer::among(&entries).ok_or("an offer")?;
    let opened = ReadingFolder::open(&files, folder, Trust::Contents, within())?;
    assert_eq!(offer.folder(), opened.weights().to_string());
    Ok(())
}

#[test]
fn a_folder_that_holds_the_recipes_alone_tells_its_parts_and_opens_as_no_whole_model() -> Tested {
    let (files, whole, bare) = (Lying::new(), Path::new("whole"), Path::new("bare"));
    let deadline = within();
    for part in stubs(&files, whole)? {
        let recipe = part.join("package.json");
        let bytes = files.read(&recipe, 0, files.length(&recipe)?, deadline)?;
        files.write(&bare.join(leaf(&part)).join("package.json"), &bytes)?;
    }
    let (known, told) =
        (ReadingFolder::open(&files, whole, Trust::Name, deadline)?, ReadingFolder::lying(&files, bare, deadline)?);
    let parts = |model: &ReadingFolder| -> Vec<(ModelKind, ContentHash)> {
        model.parts().iter().map(|part| (part.kind, part.name)).collect()
    };
    assert_eq!((parts(&told), told.weights()), (parts(&known), known.weights()));
    assert_eq!(parts(&told).iter().map(|part| part.0).collect::<Vec<_>>(), PAGE_KINDS);
    assert!(told.parts().iter().all(|part| part.folder.starts_with(bare)));
    let refused = ReadingFolder::open(&files, bare, Trust::Name, deadline).err();
    assert!(matches!(refused, Some(Unfit::Unreadable(_))), "{refused:?}");
    Ok(())
}
