use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::drawn_line::ReferencePage;
use sift_model::lines_package::{LinesPackage, LinesReference};
use sift_model::lines_recipe::LinesRecipe;
use sift_model::package::Trust;
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::reading_models::{lines_recipe, lines_stub, reader_stub};
use sift_testkit::tiny_lines::TINY_LETTERS;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LINED: &str = "{\"kind\":\"lines\",\"strip\":64,\"classes\":8,\"files\":{\"letters\":\"letters.json\",\
    \"reference\":\"reference.json\",\"detector\":\"detector.onnx\",\"recogniser\":\"recogniser.onnx\"}}";

struct LinesShelf {
    memory: Memory,
    deadline: Deadline,
}

impl LinesShelf {
    fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
        Self { memory: Memory::from(clock), deadline }
    }

    fn opened(&self, folder: &Path, trust: Trust<'_>) -> Result<LinesPackage, Unfit> {
        LinesPackage::open(&self.memory, folder, trust, self.deadline)
    }

    fn holding(&self, file: &str, bytes: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
        let folder = lines_stub(&self.memory, &PathBuf::from(file), "one")?;
        self.memory.remove(&folder.join(file))?;
        self.memory.write(&folder.join(file), bytes)?;
        Ok(self.opened(&folder, Trust::Name).err().map_or_else(String::new, |unfit| unfit.to_string()))
    }
}

#[test]
fn a_recipe_of_a_line_model_is_written_and_read_back_as_it_was() -> Tested {
    let recipe = lines_recipe();
    assert_eq!(recipe.text(), LINED);
    assert_eq!(LinesRecipe::read(LINED.as_bytes())?, recipe);
    assert_eq!(recipe.listed(), ["letters.json", "reference.json", "detector.onnx", "recogniser.onnx"]);
    Ok(())
}

#[test]
fn a_recipe_that_is_no_line_model_s_is_refused_with_what_is_wrong() {
    let cases = [
        (LINED.replace("\"lines\"", "\"layout\""), "has the kind `layout`, where a line model's is `lines`"),
        (LINED.replace("\"strip\":64", "\"strip\":0"), "has a `strip` of 0, which must lie between 1 and 256"),
        (LINED.replace("\"classes\":8", "\"classes\":65537"), "has a `classes` of 65537, which must lie between 1 and"),
        (LINED.replace("\"strip\":64", "\"strip\":64,\"tall\":2"), "has the key `tall` in the recipe, which sift"),
        (LINED.replace("detector.onnx", "letters.json"), "names the file `letters.json` twice"),
        (LINED.replace("\"detector\":\"detector.onnx\",", ""), "lacks `detector`"),
        (LINED.replace("{\"letters\"", "{\"extra\":\"a\",\"letters\""), "has the key `extra` in `files`"),
        (LINED.replace("}}", "}"), "is not JSON"),
    ];
    for (text, what) in cases {
        let said = LinesRecipe::read(text.as_bytes()).err().map_or_else(String::new, |unfit| unfit.to_string());
        assert!(said.contains(what), "{what}: {said}");
    }
    let outside = LINED.replace("recogniser.onnx", "../recogniser.onnx");
    assert_eq!(LinesRecipe::read(outside.as_bytes()), Err(Unfit::Outside("../recogniser.onnx".to_owned())));
}

#[test]
fn a_reference_of_lines_is_read_back_and_refused_when_it_is_none() -> Tested {
    let reference = LinesReference { lines: vec!["a \"cab\"".to_owned(), "Tiefe 3 m".to_owned()] };
    let text = "{\"lines\":[\"a \\\"cab\\\"\",\"Tiefe 3 m\"]}";
    assert_eq!(reference.text(), text);
    assert_eq!(LinesReference::read(text.as_bytes())?, reference);
    assert_eq!(LinesReference::read(LinesReference::default().text().as_bytes())?, LinesReference::default());
    let many = format!("{{\"lines\":[{}]}}", vec!["\"a\""; 65].join(","));
    let cases = [
        ("{\"lines\":[1]}", "has in `lines` what is no text"),
        ("{\"lines\":\"a\"}", "has `lines` that are not a list"),
        ("{\"words\":[]}", "has the key `words` in the reference"),
        (many.as_str(), "lists 65 `lines`, more than 64"),
    ];
    for (given, what) in cases {
        let said = LinesReference::read(given.as_bytes()).err().map_or_else(String::new, |unfit| unfit.to_string());
        assert!(said.contains(what), "{what}: {said}");
    }
    Ok(())
}

#[test]
fn the_page_that_proves_a_line_model_shows_one_word_in_block_letters() {
    let page = LinesReference::page();
    assert_eq!((page.height, page.width, page.pixels.len()), (512, 768, 1_179_648));
    let shown = |row: usize| -> String {
        let dots = (32..74).map(|column| page.pixels.get((row * 3 * 768 + column * 3) * 3 + 1));
        dots.map(|tone| if tone == Some(&20) { '#' } else { '.' }).collect()
    };
    let word: Vec<String> = (39..48).map(shown).collect();
    let blank = ".".repeat(42);
    let wanted = [
        blank.as_str(),
        "#...#..###..####..####...###..#...#.####..",
        "#...#.#...#.#...#.#...#.#...#.#...#.#...#.",
        "#...#.#...#.#...#.#...#.#...#.#...#.#...#.",
        "#####.#####.####..####..#...#.#...#.####..",
        "#...#.#...#.#.#...#...#.#...#.#...#.#.#...",
        "#...#.#...#.#..#..#...#.#...#.#...#.#..#..",
        "#...#.#...#.#...#.####...###...###..#...#.",
        blank.as_str(),
    ];
    assert_eq!(word, wanted);
    let inked = |ink: u8| page.pixels.iter().map(|tone| usize::from(*tone == ink)).sum::<usize>();
    let dots = wanted.iter().flat_map(|row| row.chars()).filter(|dot| *dot == '#').count();
    assert_eq!((inked(20), inked(250)), (dots * 27, 1_179_648 - dots * 27));
}

const HARBOUR: &str = "HARBOUR";
const SHOWN: [&str; 6] =
    ["HARBOUR HOUR", "ROAR AURA BAR", "ABHOR HURRAH", "BOAR RUB OUR", "ARBOUR HUB", "HOAR BARB OAR"];

struct DotsAt {
    top: usize,
    left: usize,
    columns: usize,
}

fn dotted(page: &ReferencePage, at: &DotsAt, rows: usize) -> Vec<String> {
    let near = |first: usize, dot: usize| first.saturating_add(dot.saturating_mul(3));
    let inked = |row: usize, column: usize| {
        let place = near(at.top, row).saturating_mul(page.width).saturating_add(near(at.left, column));
        page.pixels.get(place.saturating_mul(3)) == Some(&20)
    };
    let line = |row: usize| (0..at.columns).map(|column| if inked(row, column) { '#' } else { '.' }).collect();
    (0..rows).map(line).collect()
}

#[test]
fn the_picture_that_proves_a_describer_shows_fifteen_words_in_six_lines() {
    let harbour = dotted(&LinesReference::page(), &DotsAt { top: 120, left: 96, columns: 42 }, 7);
    let picture = DescribingPackage::picture();
    assert_eq!((picture.height, picture.width, picture.pixels.len()), (308, 336, 310_464));
    let shown = dotted(&picture, &DotsAt { top: 33, left: 53, columns: 78 }, 72);
    for (words, lines) in SHOWN.iter().zip(shown.chunks(12)) {
        for (row, line) in harbour.iter().zip(lines) {
            let letter =
                |letter: char| HARBOUR.find(letter).and_then(|at| row.get(at * 6..at * 6 + 6)).unwrap_or("......");
            let letters: String = words.chars().map(letter).collect();
            assert_eq!(line, &format!("{letters:.<78}"), "{words}");
        }
        assert!(lines.iter().skip(7).all(|line| !line.contains('#')));
    }
    let inked: usize = picture.pixels.iter().map(|tone| usize::from(*tone == 20)).sum();
    assert_eq!(inked, shown.concat().matches('#').count() * 3 * 3 * 3);
}

#[test]
fn a_package_of_a_line_model_opens_with_its_letters_and_names_its_graphs() -> Tested {
    let shelf = LinesShelf::new();
    let folder = lines_stub(&shelf.memory, Path::new("packs"), "one")?;
    let package = shelf.opened(&folder, Trust::Contents)?;
    assert_eq!(folder.file_name(), Some(std::ffi::OsStr::new(&package.name().to_string())));
    assert_eq!((package.recipe(), package.letters()), (&lines_recipe(), TINY_LETTERS.map(str::to_owned).as_slice()));
    assert_eq!(package.reference().lines, ["cab"]);
    let pieces = package.pieces();
    assert_eq!((pieces.detector, pieces.recogniser), (folder.join("detector.onnx"), folder.join("recogniser.onnx")));
    assert!(LinesPackage::is_one(&shelf.memory, &folder, shelf.deadline)?);
    let reader = reader_stub(&shelf.memory, Path::new("packs"), "one")?;
    assert!(!LinesPackage::is_one(&shelf.memory, &reader, shelf.deadline)?);
    Ok(())
}

#[test]
fn a_package_of_a_line_model_that_was_altered_or_whose_letters_do_not_fit_is_refused() -> Tested {
    let shelf = LinesShelf::new();
    let folder = lines_stub(&shelf.memory, Path::new("packs"), "one")?;
    shelf.memory.remove(&folder.join("detector.onnx"))?;
    shelf.memory.write(&folder.join("detector.onnx"), b"other")?;
    assert!(matches!(shelf.opened(&folder, Trust::Contents), Err(Unfit::Altered { .. })));
    assert_eq!(shelf.opened(&folder, Trust::Name)?.recipe(), &lines_recipe());
    let large = vec![b' '; (4 << 20) + 1];
    let cases: [(&str, &[u8], &str); 8] = [
        ("recogniser.onnx", b"", "`recogniser.onnx` cannot be used, as it is empty"),
        ("letters.json", b"[\"a\",\"b\"]", "`letters.json` cannot be used, as it holds 2 letters, where the recipe's"),
        ("letters.json", b"[\"a\",2]", "`letters.json` cannot be used, as it is no list of letters"),
        ("letters.json", b"{}", "`letters.json` cannot be used, as it is no list of letters"),
        ("letters.json", b"[", "`letters.json` cannot be used, as it is not JSON"),
        ("letters.json", &large, "`letters.json` cannot be used, as it is larger than 4 MiB"),
        ("reference.json", b"{\"lines\":[0]}", "`reference.json` cannot be used, as it has in `lines` what is no text"),
        ("package.json", b"{\"kind\":\"layout\"}", "has the kind `layout`, where a line model's is `lines`"),
    ];
    for (round, (file, bytes, what)) in cases.into_iter().enumerate() {
        let said = LinesShelf::new().holding(file, bytes)?;
        assert!(said.contains(what), "case {round}: {said}");
    }
    Ok(())
}
