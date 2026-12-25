use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::layout_package::{
    LAYOUT_BOX_SLACK, LAYOUT_SURE_SLACK, LayoutCandidate, LayoutPackage, LayoutReference,
};
use sift_model::layout_recipe::{LayoutNames, LayoutParts, LayoutRecipe};
use sift_model::package::{Device, Trust};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn parts(folder: &str) -> LayoutParts {
    LayoutParts { graph: format!("{folder}/layout.onnx"), weights: format!("{folder}/weights.safetensors") }
}

fn layout_recipe() -> LayoutRecipe {
    let files = LayoutNames { reference: "reference.json".to_owned(), gpu: parts("gpu"), cpu: parts("cpu") };
    let labels = ["text", "table", "a \"picture\""].map(str::to_owned).to_vec();
    LayoutRecipe { side: 64, queries: 6, labels, files }
}

const LAID: &str = "{\"kind\":\"layout\",\"side\":64,\"queries\":6,\"labels\":[\"text\",\"table\",\"a \\\"picture\\\"\"],\
    \"files\":{\"reference\":\"reference.json\",\"gpu\":{\"graph\":\"gpu/layout.onnx\",\
    \"weights\":\"gpu/weights.safetensors\"},\"cpu\":{\"graph\":\"cpu/layout.onnx\",\
    \"weights\":\"cpu/weights.safetensors\"}}}";

const FOUND: &str = "{\"kinds\":[2,0],\"sure\":[0.7251,0.2377],\"bounds\":[0.49917,0.70053,0.60518,0.30431,\
    0.25000,0.12500,0.50000,0.75000]}";

fn found() -> LayoutReference {
    let first = LayoutCandidate { kind: 2, sure: 0.7251, bounds: [0.49917, 0.70053, 0.60518, 0.30431] };
    let second = LayoutCandidate { kind: 0, sure: 0.2377, bounds: [0.25, 0.125, 0.5, 0.75] };
    LayoutReference { found: vec![first, second] }
}

#[test]
fn a_layout_recipe_is_written_and_read_back_as_it_was() -> Tested {
    let recipe = layout_recipe();
    assert_eq!(recipe.text(), LAID);
    assert_eq!(LayoutRecipe::read(LAID.as_bytes())?, recipe);
    let listed = ["reference.json", "gpu/layout.onnx", "gpu/weights.safetensors", "cpu/layout.onnx"];
    assert_eq!(recipe.listed().get(..4), Some(listed.as_slice()));
    assert_eq!(recipe.listed().last(), Some(&"cpu/weights.safetensors"));
    Ok(())
}

#[test]
fn a_recipe_that_is_no_layout_recipe_is_refused_with_what_is_wrong() {
    let advice = "the package file `package.json` cannot be used, as it ";
    let long = format!("\"{}\"", "x".repeat(65));
    let many = vec!["\"text\""; 257].join(",");
    let cases = [
        (LAID.replace("\"layout\"", "\"reading\""), "has the kind `reading`, where a layout model's is `layout`"),
        (LAID.replace("\"queries\":6", "\"queries\":6,\"depth\":3"), "has the key `depth` in the recipe, which sift"),
        (LAID.replace("gpu/layout.onnx", "cpu/layout.onnx"), "names the file `cpu/layout.onnx` twice"),
        (LAID.replace("\"side\":64", "\"side\":0"), "has a `side` of 0, which must lie between 1 and 4096"),
        (LAID.replace("\"queries\":6", "\"queries\":5000"), "has a `queries` of 5000, which must lie between 1 and"),
        (LAID.replace("[\"text\",\"table\",\"a \\\"picture\\\"\"]", "[]"), "lists 0 `labels`, where 1 to 256 are"),
        (LAID.replace("[\"text\",\"table\",\"a \\\"picture\\\"\"]", &format!("[{many}]")), "lists 257 `labels`, where"),
        (LAID.replace("[\"text\",\"table\",\"a \\\"picture\\\"\"]", "\"text\""), "has `labels` that are not a list"),
        (LAID.replace("\"table\"", "7"), "has a label that is no text of 1 to 64 bytes"),
        (LAID.replace("\"table\"", "\"\""), "has a label that is no text of 1 to 64 bytes"),
        (LAID.replace("\"table\"", &long), "has a label that is no text of 1 to 64 bytes"),
        (LAID.replace(",\"weights\":\"gpu/weights.safetensors\"", ""), "lacks `weights`"),
    ];
    for (text, what) in cases {
        let said = LayoutRecipe::read(text.as_bytes()).err().map_or_else(String::new, |unfit| unfit.to_string());
        assert!(said.starts_with(advice) && said.contains(what), "{what}: {said}");
    }
}

#[test]
fn a_layout_reference_is_read_back_and_refused_when_its_lists_do_not_fit() -> Tested {
    let reference = found();
    assert_eq!(reference.text(), FOUND);
    assert_eq!(LayoutReference::read(FOUND.as_bytes())?, reference);
    let refused =
        |text: String| LayoutReference::read(text.as_bytes()).err().map_or_else(String::new, |unfit| unfit.to_string());
    let kinds: Vec<String> = (0..65).map(|kind| kind.to_string()).collect();
    let cases = [
        (FOUND.replace("[2,0]", "[2,-1]"), "has a kind that is not a whole number"),
        (FOUND.replace("[2,0]", "[2,4294967296]"), "has a kind that is not a whole number"),
        (FOUND.replace("[2,0]", "2"), "has `kinds` that are not a list"),
        (FOUND.replace("[2,0]", &format!("[{}]", kinds.join(","))), "lists 65 `kinds`, more than 64"),
        (FOUND.replace("0.2377", "1.5"), "has in `sure` what is no share between 0 and 1"),
        (FOUND.replace("0.2377", "\"high\""), "has in `sure` what is no share between 0 and 1"),
        (FOUND.replace("0.30431", "\"wide\""), "has in `bounds` what is no number"),
        (FOUND.replace("[2,0]", "[2]"), "lists 2 `sure` and 8 `bounds` for 1 `kinds`"),
        (FOUND.replace(",0.75000", ""), "lists 2 `sure` and 7 `bounds` for 2 `kinds`"),
    ];
    for (text, what) in cases {
        let said = refused(text);
        assert!(said.contains(what), "{what}: {said}");
    }
    Ok(())
}

#[test]
fn a_run_meets_its_reference_while_every_recorded_box_has_a_near_one_of_its_kind() {
    let reference = found();
    let near = |candidate: &LayoutCandidate, by: f64| LayoutCandidate {
        kind: candidate.kind,
        sure: by.mul_add(-LAYOUT_SURE_SLACK, candidate.sure),
        bounds: candidate.bounds.map(|number| by.mul_add(LAYOUT_BOX_SLACK, number)),
    };
    let stray = LayoutCandidate { kind: 1, sure: 0.9, bounds: [0.5; 4] };
    let seen: Vec<LayoutCandidate> =
        reference.found.iter().rev().map(|found| near(found, 0.9)).chain([stray]).collect();
    assert_eq!(reference.unlike(&seen), None);
    let with = |place: usize, other: LayoutCandidate| {
        let mut changed = seen.clone();
        if let Some(held) = changed.get_mut(place) {
            *held = other;
        }
        reference.unlike(&changed)
    };
    let (first, second) =
        (reference.found.first().copied().unwrap_or(stray), reference.found.get(1).copied().unwrap_or(stray));
    assert_eq!(with(1, LayoutCandidate { kind: 1, ..first }), Some(0));
    assert_eq!(with(1, LayoutCandidate { sure: 1.1_f64.mul_add(LAYOUT_SURE_SLACK, first.sure), ..first }), Some(0));
    let wider = [first.bounds[0], first.bounds[1], first.bounds[2], 1.1_f64.mul_add(LAYOUT_BOX_SLACK, first.bounds[3])];
    assert_eq!(with(1, LayoutCandidate { bounds: wider, ..first }), Some(0));
    assert_eq!(with(0, LayoutCandidate { bounds: second.bounds.map(|number| number - 0.02), ..second }), Some(1));
    assert_eq!(with(0, LayoutCandidate { sure: f64::NAN, ..second }), Some(1));
    assert_eq!(reference.unlike(&[]), Some(0));
    assert_eq!(LayoutReference { found: Vec::new() }.unlike(&[]), None);
}

#[test]
fn the_reference_page_is_drawn_by_a_fixed_rule_with_lines_of_ink_and_a_grey_figure() {
    let page = LayoutReference::pixels(100);
    assert_eq!(page.len(), 30_000);
    let at = |colour: usize, row: usize, column: usize| page.get(colour * 10_000 + row * 100 + column).copied();
    assert_eq!(
        [at(0, 0, 0), at(0, 10, 10), at(0, 11, 89), at(0, 10, 90), at(0, 10, 9)],
        [255, 40, 40, 255, 255].map(Some)
    );
    assert_eq!([at(0, 12, 50), at(0, 43, 50), at(0, 46, 50), at(0, 7, 50)], [255, 40, 255, 255].map(Some));
    assert_eq!(
        [at(0, 60, 30), at(0, 55, 20), at(0, 84, 79), at(0, 85, 79), at(0, 60, 80)],
        [138, 101, 111, 255, 255].map(Some)
    );
    assert_eq!([at(1, 60, 30), at(2, 60, 30), at(2, 99, 99), at(3, 0, 0)], [Some(138), Some(138), Some(255), None]);
    assert_eq!(LayoutReference::pixels(0), Vec::<u8>::new());
}

struct LayoutShelf {
    memory: Memory,
    clock: Arc<dyn Clock>,
}

struct Swap<'a> {
    file: &'a str,
    bytes: &'a [u8],
}

impl LayoutShelf {
    fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        Self { memory: Memory::from(Arc::clone(&clock)), clock }
    }

    fn deadline(&self) -> Deadline {
        Deadline::within(self.clock.as_ref(), Duration::from_secs(60))
    }

    fn fill(&self, folder: &Path, swap: Option<&Swap<'_>>) -> Tested {
        let recipe = layout_recipe();
        let held = |file: &str, usual: Vec<u8>| {
            swap.filter(|swap| swap.file == file).map_or(usual, |swap| swap.bytes.to_vec())
        };
        self.memory.write(&folder.join("package.json"), &held("package.json", recipe.text().into_bytes()))?;
        for file in recipe.listed() {
            let usual = if file == "reference.json" { FOUND.as_bytes().to_vec() } else { file.as_bytes().to_vec() };
            self.memory.write(&folder.join(file), &held(file, usual))?;
        }
        Ok(())
    }

    fn packed(&self, label: &str, swaps: [Option<&Swap<'_>>; 2]) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let [drafted, shelved] = swaps;
        let draft = Path::new("drafts").join(label);
        self.fill(&draft, drafted)?;
        let name = LayoutPackage::identity(&self.memory, &draft, self.deadline())?;
        let folder = Path::new("packs").join(label).join(name.to_string());
        self.fill(&folder, shelved)?;
        Ok(folder)
    }

    fn refusal(&self, folder: &Path) -> String {
        let opened = LayoutPackage::open(&self.memory, folder, Trust::Contents, self.deadline());
        opened.err().map_or_else(String::new, |unfit| unfit.to_string())
    }
}

#[test]
fn a_layout_package_opens_under_the_name_of_its_contents_and_names_its_files() -> Tested {
    let shelf = LayoutShelf::new();
    let folder = shelf.packed("plain", [None, None])?;
    let package = LayoutPackage::open(&shelf.memory, &folder, Trust::Contents, shelf.deadline())?;
    assert_eq!(folder.file_name(), Some(std::ffi::OsStr::new(&package.name().to_string())));
    assert_eq!(package.recipe(), &layout_recipe());
    assert_eq!(package.reference(), &found());
    let (single, half) = (package.files(Device::Cpu), package.files(Device::Gpu));
    assert_eq!(
        (single.graph, single.weights),
        (folder.join("cpu/layout.onnx"), folder.join("cpu/weights.safetensors"))
    );
    assert_eq!((half.graph, half.weights), (folder.join("gpu/layout.onnx"), folder.join("gpu/weights.safetensors")));
    assert!(LayoutPackage::is_one(&shelf.memory, &folder, shelf.deadline())?);
    shelf.memory.write(Path::new("other/package.json"), b"{\"kind\":\"reading\"}")?;
    assert!(!LayoutPackage::is_one(&shelf.memory, Path::new("other"), shelf.deadline())?);
    Ok(())
}

#[test]
fn a_layout_package_that_was_altered_is_hollow_unnamed_or_holds_a_broken_reference_is_refused() -> Tested {
    let shelf = LayoutShelf::new();
    let other = Swap { file: "gpu/layout.onnx", bytes: b"other" };
    let altered = shelf.packed("altered", [None, Some(&other)])?;
    let opened = LayoutPackage::open(&shelf.memory, &altered, Trust::Contents, shelf.deadline());
    assert!(matches!(opened, Err(Unfit::Altered { .. })));
    let trusted = LayoutPackage::open(&shelf.memory, &altered, Trust::Name, shelf.deadline())?;
    assert_eq!(trusted.recipe(), &layout_recipe());
    let nothing = Swap { file: "cpu/weights.safetensors", bytes: b"" };
    let hollow = shelf.packed("hollow", [Some(&nothing), Some(&nothing)])?;
    let empty = "the package file `cpu/weights.safetensors` cannot be used, as it is empty: build the package again \
                 with the packer";
    assert_eq!(shelf.refusal(&hollow), empty);
    let odd = Swap { file: "reference.json", bytes: b"{\"kinds\":[1],\"sure\":[2],\"bounds\":[0,0,0,0]}" };
    let broken = shelf.packed("broken", [Some(&odd), Some(&odd)])?;
    let said = "the package file `reference.json` cannot be used, as it has in `sure` what is no share between 0 and \
                1: build the package again with the packer";
    assert_eq!(shelf.refusal(&broken), said);
    shelf.fill(Path::new("packs/unnamed"), None)?;
    let unnamed = LayoutPackage::open(&shelf.memory, Path::new("packs/unnamed"), Trust::Name, shelf.deadline());
    assert!(matches!(unnamed, Err(Unfit::Name(_))));
    let unpacked = LayoutPackage::open(&shelf.memory, Path::new("nowhere"), Trust::Contents, shelf.deadline());
    assert!(matches!(unpacked, Err(Unfit::Unpacked(_))));
    Ok(())
}
