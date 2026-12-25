use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::package::{Device, Trust};
use sift_model::reading_package::{ReadingPackage, ReadingReference, SURE_SLACK, TIE_SHARE};
use sift_model::reading_recipe::{ReaderNames, ReaderParts, ReadingRecipe};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::tiny_reader::reader_tokenizer;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn parts(folder: &str) -> ReaderParts {
    let named = |name: &str| format!("{folder}/{name}");
    ReaderParts {
        decoder: named("decoder.onnx"),
        fold: named("fold.onnx"),
        seat: named("seat.onnx"),
        blank: named("blank.onnx"),
        stack: named("stack.onnx"),
        weights: named("weights.safetensors"),
        sight: named("sight/sight.onnx"),
        sight_weights: named("sight/weights.safetensors"),
    }
}

fn recipe() -> ReadingRecipe {
    let files = ReaderNames {
        tokenizer: "tokenizer.json".to_owned(),
        reference: "reference.json".to_owned(),
        gpu: parts("gpu"),
        cpu: parts("cpu"),
    };
    ReadingRecipe {
        vocabulary: 40,
        most_words: 64,
        layers: 2,
        hidden: 32,
        kv_heads: 2,
        head_dim: 16,
        patch: 2,
        merge: 2,
        side: 3,
        least_pixels: 16,
        most_pixels: 4096,
        files,
    }
}

const WRITTEN: &str = "{\"kind\":\"reading\",\"vocabulary\":40,\"most_words\":64,\"layers\":2,\"hidden\":32,\"kv_heads\":2,\"head_dim\":16,\
    \"patch\":2,\
    \"merge\":2,\"side\":3,\"least_pixels\":16,\"most_pixels\":4096,\"files\":{\"tokenizer\":\"tokenizer.json\",\
    \"reference\":\"reference.json\",\"gpu\":{\"decoder\":\"gpu/decoder.onnx\",\"fold\":\"gpu/fold.onnx\",\
    \"seat\":\"gpu/seat.onnx\",\"blank\":\"gpu/blank.onnx\",\"stack\":\"gpu/stack.onnx\",\
    \"weights\":\"gpu/weights.safetensors\",\"sight\":\"gpu/sight/sight.onnx\",\
    \"sight_weights\":\"gpu/sight/weights.safetensors\"},\"cpu\":{\"decoder\":\"cpu/decoder.onnx\",\
    \"fold\":\"cpu/fold.onnx\",\"seat\":\"cpu/seat.onnx\",\"blank\":\"cpu/blank.onnx\",\"stack\":\"cpu/stack.onnx\",\
    \"weights\":\"cpu/weights.safetensors\",\
    \"sight\":\"cpu/sight/sight.onnx\",\"sight_weights\":\"cpu/sight/weights.safetensors\"}}}";

#[test]
fn a_reading_recipe_is_written_and_read_back_as_it_was() -> Tested {
    let recipe = recipe();
    assert_eq!(recipe.text(), WRITTEN);
    assert_eq!(ReadingRecipe::read(WRITTEN.as_bytes())?, recipe);
    assert_eq!(recipe.listed().len(), 18);
    Ok(())
}

#[test]
fn a_recipe_that_is_no_reading_recipe_is_refused_with_what_is_wrong() {
    let advice = "the package file `package.json` cannot be used, as it ";
    let cases = [
        (
            WRITTEN.replace("\"reading\"", "\"embedding\""),
            "has the kind `embedding`, where a reading model's is `reading`",
        ),
        (
            WRITTEN.replace("\"layers\":2", "\"layers\":2,\"depth\":3"),
            "has the key `depth` in the recipe, which sift does not know",
        ),
        (WRITTEN.replace("cpu/fold.onnx", "../fold.onnx"), ""),
        (WRITTEN.replace("cpu/fold.onnx", "cpu/blank.onnx"), "names the file `cpu/blank.onnx` twice"),
        (
            WRITTEN.replace("\"least_pixels\":16", "\"least_pixels\":8192"),
            "has `least_pixels` of 8192, more than its `most_pixels` of 4096",
        ),
        (WRITTEN.replace("\"side\":3", "\"side\":0"), "has a `side` of 0, which must lie between 1 and 1024"),
        (WRITTEN.replace(",\"sight_weights\":\"gpu/sight/weights.safetensors\"", ""), "lacks `sight_weights`"),
    ];
    for (text, what) in cases {
        let said = ReadingRecipe::read(text.as_bytes()).err().map_or_else(String::new, |unfit| unfit.to_string());
        assert!(said.contains(what) && (what.is_empty() || said.starts_with(advice)), "{said}");
    }
}

#[test]
fn a_reference_is_read_back_and_draws_its_picture_by_a_fixed_rule() -> Tested {
    let reference = ReadingReference { height: 2, width: 3, words: vec![7, 12, 9], sure: vec![0.9312, 0.5, 1.0] };
    let written = "{\"height\":2,\"width\":3,\"words\":[7,12,9],\"sure\":[0.9312,0.5000,1.0000]}";
    assert_eq!(reference.text(), written);
    assert_eq!(ReadingReference::read(written.as_bytes())?, reference);
    assert_eq!(reference.pixels(), [11, 48, 85, 122, 159, 196, 233, 19, 56, 93, 130, 167, 204, 241, 27, 64, 101, 138]);
    let refused = |text: &str| ReadingReference::read(text.as_bytes()).err().map(|unfit| unfit.to_string());
    let said = refused("{\"height\":2,\"width\":3,\"words\":[7,-1],\"sure\":[0.5,0.5]}").unwrap_or_default();
    assert!(said.contains("has a word that is not a whole number"), "{said}");
    let listless = refused("{\"height\":2,\"width\":3,\"words\":7,\"sure\":[]}").unwrap_or_default();
    assert!(listless.contains("has `words` that are not a list"), "{listless}");
    for share in ["1.5", "-0.1", "\"high\""] {
        let odd =
            refused(&format!("{{\"height\":2,\"width\":3,\"words\":[7],\"sure\":[{share}]}}")).unwrap_or_default();
        assert!(odd.contains("has in `sure` what is no share between 0 and 1"), "{odd}");
    }
    let uneven = refused("{\"height\":2,\"width\":3,\"words\":[7,9],\"sure\":[0.5]}").unwrap_or_default();
    assert!(uneven.contains("lists 1 `sure` for 2 `words`"), "{uneven}");
    Ok(())
}

#[test]
fn two_readings_agree_while_their_shares_are_near_and_until_a_word_parts_them() {
    let read = |words: &[u32], sure: &[f64]| ReadingReference {
        height: 2,
        width: 3,
        words: words.to_vec(),
        sure: sure.to_vec(),
    };
    let reference = read(&[7, 12, 9, 4], &[0.95, 0.40, 0.80, 0.70]);
    assert_eq!(reference.unlike(&reference), None);
    assert_eq!(reference.unlike(&read(&[7, 12, 9, 4], &[0.95, 0.429, 0.771, 0.70])), None);
    assert_eq!(reference.unlike(&read(&[7, 12, 9, 4], &[0.95, 0.44, 0.80, 0.70])), Some(1));
    assert_eq!(reference.unlike(&read(&[7, 12, 9, 4], &[0.95, 0.40, 0.76, 0.70])), Some(2));
    assert_eq!(reference.unlike(&read(&[7, 13, 2, 2], &[0.95, 0.41, 0.10, 0.10])), None);
    assert_eq!(reference.unlike(&read(&[8, 12, 9, 4], &[0.10, 0.40, 0.80, 0.70])), Some(0));
    assert_eq!(reference.unlike(&read(&[7, 12, 9, 4], &[0.95, f64::NAN, 0.80, 0.70])), Some(1));
    assert_eq!(reference.unlike(&read(&[7, 12, 9], &[0.95, 0.40, 0.80])), Some(3));
    assert_eq!(reference.unlike(&read(&[7, 12, 9, 4], &[0.95, 0.40, 0.80])), Some(4));
    assert_eq!(SURE_SLACK.to_bits(), 0.03_f64.to_bits());
}

#[test]
fn a_word_that_differs_passes_only_where_both_readings_were_all_but_tied() {
    let read = |words: &[u32], sure: &[f64]| ReadingReference {
        height: 2,
        width: 3,
        words: words.to_vec(),
        sure: sure.to_vec(),
    };
    let reference = read(&[7, 12, 9, 4], &[0.95, 0.40, 0.80, 0.70]);
    assert_eq!(reference.unlike(&read(&[8, 12, 9, 4], &[0.95, 0.40, 0.80, 0.70])), Some(0));
    let tied = read(&[7, 12], &[0.52, 0.53]);
    assert_eq!(tied.unlike(&read(&[8, 12], &[0.52, 0.53])), None);
    assert_eq!(tied.unlike(&read(&[7, 13], &[0.52, 0.53])), Some(1));
    assert_eq!(tied.unlike(&read(&[8, 12], &[0.535, 0.53])), Some(0));
    assert_eq!(read(&[7], &[0.535]).unlike(&read(&[8], &[0.52])), Some(0));
    assert_eq!(TIE_SHARE.to_bits(), 0.53_f64.to_bits());
}

struct Shelf {
    memory: Memory,
    clock: Arc<dyn Clock>,
}

impl Shelf {
    fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        Self { memory: Memory::from(Arc::clone(&clock)), clock }
    }

    fn deadline(&self) -> Deadline {
        Deadline::within(self.clock.as_ref(), Duration::from_secs(60))
    }

    fn fill(&self, folder: &Path, change: Option<&Change<'_>>) -> Tested {
        let recipe = recipe();
        let stated = change.filter(|change| change.file == "package.json").map(|change| change.bytes.to_vec());
        self.memory.write(&folder.join("package.json"), &stated.unwrap_or_else(|| recipe.text().into_bytes()))?;
        for file in recipe.listed() {
            let bytes = match (file, change) {
                (changed, Some(change)) if changed == change.file => change.bytes.to_vec(),
                ("tokenizer.json", _) => reader_tokenizer().into_bytes(),
                ("reference.json", _) => {
                    let (words, sure) = (vec![7, 12], vec![0.9, 0.4]);
                    ReadingReference { height: 8, width: 12, words, sure }.text().into_bytes()
                }
                (other, _) => other.as_bytes().to_vec(),
            };
            self.memory.write(&folder.join(file), &bytes)?;
        }
        Ok(())
    }

    fn packed(&self, label: &str, changes: [Option<&Change<'_>>; 2]) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let [drafted, shelved] = changes;
        let draft = Path::new("drafts").join(label);
        self.fill(&draft, drafted)?;
        let name = ReadingPackage::identity(&self.memory, &draft, self.deadline())?;
        let folder = Path::new("packs").join(label).join(name.to_string());
        self.fill(&folder, shelved)?;
        Ok(folder)
    }
}

struct Change<'a> {
    file: &'a str,
    bytes: &'a [u8],
}

#[test]
fn a_reading_package_opens_under_the_name_of_its_contents_and_names_its_files() -> Tested {
    let shelf = Shelf::new();
    let folder = shelf.packed("plain", [None, None])?;
    let package = ReadingPackage::open(&shelf.memory, &folder, Trust::Contents, shelf.deadline())?;
    assert_eq!(folder.file_name(), Some(std::ffi::OsStr::new(&package.name().to_string())));
    assert_eq!(package.recipe(), &recipe());
    assert_eq!(package.reference().words, [7, 12]);
    assert_eq!(package.tokenizer(), reader_tokenizer().as_bytes());
    assert_eq!(package.files(Device::Cpu).sight, folder.join("cpu/sight/sight.onnx"));
    assert_eq!(package.files(Device::Gpu).decoder, folder.join("gpu/decoder.onnx"));
    let cpu = package.files(Device::Cpu);
    assert_eq!((cpu.fold, cpu.blank), (folder.join("cpu/fold.onnx"), folder.join("cpu/blank.onnx")));
    Ok(())
}

#[test]
fn a_reading_package_that_was_altered_is_empty_in_a_part_or_unpacked_is_refused() -> Tested {
    let shelf = Shelf::new();
    let other = Change { file: "gpu/fold.onnx", bytes: b"other" };
    let folder = shelf.packed("altered", [None, Some(&other)])?;
    let altered = ReadingPackage::open(&shelf.memory, &folder, Trust::Contents, shelf.deadline());
    assert!(matches!(altered, Err(Unfit::Altered { .. })));
    let trusted = ReadingPackage::open(&shelf.memory, &folder, Trust::Name, shelf.deadline())?;
    assert_eq!(trusted.recipe(), &recipe());
    let nothing = Change { file: "cpu/blank.onnx", bytes: b"" };
    let hollow = shelf.packed("hollow", [Some(&nothing), Some(&nothing)])?;
    let said = ReadingPackage::open(&shelf.memory, &hollow, Trust::Contents, shelf.deadline()).err();
    let wanted =
        "the package file `cpu/blank.onnx` cannot be used, as it is empty: build the package again with the packer";
    assert_eq!(said.map(|unfit| unfit.to_string()).as_deref(), Some(wanted));
    let unpacked = ReadingPackage::open(&shelf.memory, Path::new("nowhere"), Trust::Contents, shelf.deadline());
    assert!(matches!(unpacked, Err(Unfit::Unpacked(_))));
    Ok(())
}

#[test]
fn a_reading_package_with_too_large_a_recipe_or_a_tokenizer_beyond_its_words_is_refused() -> Tested {
    let shelf = Shelf::new();
    let refused = |label: &str, recipe: String| -> Result<String, Box<dyn std::error::Error>> {
        let change = Change { file: "package.json", bytes: recipe.as_bytes() };
        let folder = shelf.packed(label, [Some(&change), Some(&change)])?;
        let opened = ReadingPackage::open(&shelf.memory, &folder, Trust::Contents, shelf.deadline());
        Ok(opened.err().map_or_else(String::new, |unfit| unfit.to_string()))
    };
    let few = refused("few", WRITTEN.replace("\"vocabulary\":40", "\"vocabulary\":5"))?;
    assert!(few.starts_with("the package file `tokenizer.json` cannot be used, as it knows the token 39,"), "{few}");
    let padded = format!("{WRITTEN}{}", " ".repeat(70_000));
    let change = Change { file: "package.json", bytes: padded.as_bytes() };
    shelf.fill(Path::new("drafts/large"), Some(&change))?;
    let said = ReadingPackage::identity(&shelf.memory, Path::new("drafts/large"), shelf.deadline()).err();
    let wanted = "the package file `package.json` cannot be used, as it is larger than 64 KiB: build the package again \
                  with the packer";
    assert_eq!(said.map(|unfit| unfit.to_string()).as_deref(), Some(wanted));
    let words: Vec<String> = (0..4097).map(|word| word.to_string()).collect();
    let many = format!("{{\"height\":2,\"width\":3,\"words\":[{}]}}", words.join(","));
    let crowded = ReadingReference::read(many.as_bytes()).err().map_or_else(String::new, |unfit| unfit.to_string());
    assert!(crowded.contains("lists 4097 `words`, more than 4096"), "{crowded}");
    Ok(())
}

#[test]
fn a_reading_is_cut_at_the_model_s_own_end_with_the_shares_of_what_stays() {
    let read = ReadingReference {
        height: 4,
        width: 6,
        words: vec![7, 9, 3, 8, 1, 5],
        sure: vec![0.9, 0.8, 0.7, 0.6, 0.5, 0.4],
    };
    let cut = read.until(&[1, 3]);
    assert_eq!((cut.words.as_slice(), cut.sure.as_slice()), ([7, 9].as_slice(), [0.9, 0.8].as_slice()));
    assert_eq!((cut.height, cut.width), (4, 6));
    assert_eq!(read.until(&[2]), read);
    assert_eq!(read.until(&[7]).words, Vec::<u32>::new());
}
