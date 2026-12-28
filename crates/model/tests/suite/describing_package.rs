use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::package::{Device, Trust};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::reading_models::{describer_stub, describing_recipe, reader_stub};
use sift_testkit::tiny_describer::describer_tokenizer;

type Tested = Result<(), Box<dyn std::error::Error>>;

const SIZES: &str = "{\"kind\":\"describing\",\"vocabulary\":40,\"most_words\":64,\"layers\":2,\"hidden\":32,\
    \"kv_heads\":2,\"head_dim\":16,\"patch\":2,\"merge\":2,\"longest\":24,\"files\":{\"tokenizer\":\"tokenizer.json\",\
    \"reference\":\"reference.json\",\"gpu\":{\"decoder\":\"gpu/decoder.onnx\",";

struct DescriberShelf {
    memory: Memory,
    deadline: Deadline,
}

impl DescriberShelf {
    fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
        Self { memory: Memory::from(clock), deadline }
    }

    fn opened(&self, folder: &Path, trust: Trust<'_>) -> Result<DescribingPackage, Unfit> {
        DescribingPackage::open(&self.memory, folder, trust, self.deadline)
    }

    fn holding(&self, file: &str, bytes: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
        let folder = describer_stub(&self.memory, &PathBuf::from("packs"), "one")?;
        self.memory.remove(&folder.join(file))?;
        self.memory.write(&folder.join(file), bytes)?;
        Ok(self.opened(&folder, Trust::Contents).err().map_or_else(String::new, |unfit| unfit.to_string()))
    }
}

#[test]
fn a_describing_recipe_is_written_and_read_back_as_it_was() -> Tested {
    let (recipe, text) = (describing_recipe(), describing_recipe().text());
    assert!(text.starts_with(SIZES), "{text}");
    assert_eq!(DescribingRecipe::read(text.as_bytes())?, recipe);
    assert_eq!(recipe.listed().len(), 18);
    Ok(())
}

#[test]
fn a_recipe_that_is_no_describing_recipe_is_refused_with_what_is_wrong() {
    let text = describing_recipe().text();
    let cases = [
        (text.replace("\"describing\"", "\"reading\""), "has the kind `reading`, where a describing model's is"),
        (text.replace("\"layers\":2", "\"layers\":257"), "has a `layers` of 257, which must lie between 1 and 256"),
        (text.replace("\"hidden\":32", "\"hidden\":0"), "has a `hidden` of 0, which must lie between 1 and 16384"),
        (text.replace("\"longest\":24", "\"longest\":4097"), "has a `longest` of 4097, which must lie between 1 and"),
        (text.replace("\"merge\":2,", ""), "lacks `merge`"),
        (text.replace("\"merge\":2,", "\"merge\":2,\"side\":3,"), "has the key `side` in the recipe, which sift"),
        (text.replace("gpu/fold.onnx", "cpu/fold.onnx"), "names the file `cpu/fold.onnx` twice"),
    ];
    for (given, what) in cases {
        let said = DescribingRecipe::read(given.as_bytes()).err().map_or_else(String::new, |unfit| unfit.to_string());
        assert!(said.contains(what), "{what}: {said}");
    }
}

#[test]
fn a_describing_package_opens_under_the_name_of_its_contents_and_names_its_files() -> Tested {
    let shelf = DescriberShelf::new();
    let folder = describer_stub(&shelf.memory, Path::new("packs"), "one")?;
    let package = shelf.opened(&folder, Trust::Contents)?;
    assert_eq!(folder.file_name(), Some(std::ffi::OsStr::new(&package.name().to_string())));
    assert_eq!(package.recipe(), &describing_recipe());
    assert_eq!(package.tokenizer(), describer_tokenizer().as_bytes());
    assert_eq!(package.reference().words, [7, 12]);
    let (single, half) = (package.files(Device::Cpu), package.files(Device::Gpu));
    assert_eq!((single.decoder, single.sight), (folder.join("cpu/decoder.onnx"), folder.join("cpu/sight/sight.onnx")));
    assert_eq!((half.fold, half.seat), (folder.join("gpu/fold.onnx"), folder.join("gpu/seat.onnx")));
    assert!(DescribingPackage::is_one(&shelf.memory, &folder, shelf.deadline)?);
    let reader = reader_stub(&shelf.memory, Path::new("packs"), "one")?;
    assert!(!DescribingPackage::is_one(&shelf.memory, &reader, shelf.deadline)?);
    Ok(())
}

#[test]
fn a_describing_package_that_was_altered_or_lacks_a_part_is_refused() -> Tested {
    let cases: [(&str, &[u8], &str); 4] = [
        ("gpu/decoder.onnx", b"other", "but its contents hash to"),
        ("cpu/seat.onnx", b"", "`cpu/seat.onnx` cannot be used, as it is empty"),
        ("tokenizer.json", b"{}", "tokenizer.json cannot be used"),
        ("reference.json", b"{}", "`reference.json` cannot be used, as it lacks `words`"),
    ];
    for (file, bytes, what) in cases {
        let said = DescriberShelf::new().holding(file, bytes)?;
        assert!(said.contains(what), "{file}: {said}");
    }
    Ok(())
}
