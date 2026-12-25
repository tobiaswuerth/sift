use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published_lines::PublishedLines;
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MANIFEST: &str = "{\"models\":{\"det\":\"det.onnx\",\"rec_base\":\"rec.onnx\",\"rec_cyr\":\"other.onnx\"},\
    \"configs\":{\"vocabs\":\"vocabs.json\"}}";
const VOCABULARIES: &str = "{\"cyr\":[\"x\"],\"base\":[\"a\",\"\u{df}\",\" \"]}";

struct Shown {
    memory: Memory,
    deadline: Deadline,
}

fn shown(manifest: &str, vocabularies: &str) -> Result<Shown, Unfit> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    let memory = Memory::from(clock);
    memory.write(Path::new("model/onnx/manifest.json"), manifest.as_bytes())?;
    memory.write(Path::new("model/onnx/vocabs.json"), vocabularies.as_bytes())?;
    memory.write(Path::new("model/config.json"), b"{\"model_type\":\"pleias-ocr\"}")?;
    memory.write(Path::new("other/config.json"), b"{\"model_type\":\"qwen3\"}")?;
    Ok(Shown { memory, deadline })
}

fn opened(manifest: &str, vocabularies: &str) -> Result<PublishedLines, Unfit> {
    let shown = shown(manifest, vocabularies)?;
    PublishedLines::open(&shown.memory, Path::new("model"), shown.deadline)
}

#[test]
fn a_published_line_model_names_its_two_networks_and_gives_its_letters() -> Tested {
    let lines = opened(MANIFEST, VOCABULARIES)?;
    let graphs = Path::new("model/onnx");
    assert_eq!((lines.detector(), lines.recogniser()), (graphs.join("det.onnx"), graphs.join("rec.onnx")));
    assert_eq!(lines.letters(), ["a", "\u{df}", " "]);
    let shown = shown(MANIFEST, VOCABULARIES)?;
    let is_one = |folder: &str| PublishedLines::is_one(&shown.memory, Path::new(folder), shown.deadline);
    assert_eq!((is_one("model")?, is_one("other")?), (true, false));
    Ok(())
}

#[test]
fn a_published_line_model_that_lacks_a_part_is_refused_with_what_it_lacks() {
    let unlisted = "`vocabs.json` cannot be used, as it holds no list of letters under `base`";
    let cases = [
        (MANIFEST.replace("\"det\":", "\"detail\":"), VOCABULARIES, "manifest.json names no file under `/models/det`"),
        (MANIFEST.replace("\"rec_base\":", "\"rec\":"), VOCABULARIES, "names no file under `/models/rec_base`"),
        (MANIFEST.replace("\"vocabs\":", "\"letters\":"), VOCABULARIES, "names no file under `/configs/vocabs`"),
        (MANIFEST.replace("\"det.onnx\"", "7"), VOCABULARIES, "names no file under `/models/det`"),
        (MANIFEST.replace("det.onnx", "../det.onnx"), VOCABULARIES, "names the file `../det.onnx`, which does not lie"),
        ("[".to_owned(), VOCABULARIES, "onnx/manifest.json is not JSON"),
        (MANIFEST.to_owned(), "[", "`vocabs.json` cannot be used, as it is not JSON"),
        (MANIFEST.to_owned(), "{\"cyr\":[\"x\"]}", unlisted),
        (MANIFEST.to_owned(), "{\"base\":[]}", unlisted),
        (MANIFEST.to_owned(), "{\"base\":[\"a\",1]}", unlisted),
        (MANIFEST.to_owned(), "{\"base\":\"abc\"}", unlisted),
    ];
    for (manifest, vocabularies, what) in cases {
        let said = opened(&manifest, vocabularies).err().map_or_else(String::new, |unfit| unfit.to_string());
        assert!(said.contains(what), "{what}: {said}");
    }
}
