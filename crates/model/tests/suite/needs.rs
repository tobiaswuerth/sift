use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::Purpose;
use sift_model::needs::usual_need;
use sift_model::rung::Rung;
use sift_model::trial::EngineTrial;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

use crate::parts::Tested;

const MEBIBYTE: u64 = 1 << 20;

struct Shelf {
    files: Memory,
    deadline: Deadline,
}

impl Shelf {
    fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
        Self { files: Memory::from(clock), deadline }
    }

    fn package(&self, kind: &str) -> Result<(), Failure> {
        self.files.write(&Path::new(kind).join("package.json"), format!("{{\"kind\":\"{kind}\"}}").as_bytes())
    }

    fn lay(&self, kind: &str, at: &str, bytes: &[u8]) -> Result<(), Failure> {
        self.files.write(&Path::new(kind).join("engines").join("a-gpu-1.0").join(at), bytes)
    }

    fn sized(&self, kind: &str, rows: u32) -> Result<(), Failure> {
        let record = format!("{{\"rows\":{rows},\"tokens\":4096}}");
        self.lay(kind, &format!("{rows}x4096/engine.json"), record.as_bytes())
    }

    fn tried(&self, kind: &str, rows: u32, mebibytes: u32) -> Result<(), Failure> {
        let trial = EngineTrial { mebibytes, tokens_a_second: 1 }.written();
        self.lay(kind, &format!("{rows}x4096/trial.json"), trial.as_bytes())
    }

    fn need(&self, kind: &str) -> Result<u64, String> {
        usual_need(&self.files, Path::new(kind), self.deadline).map_err(|unfit| unfit.to_string())
    }
}

#[test]
fn a_model_needs_what_the_engine_takes_that_it_would_open_first() -> Tested {
    let shelf = Shelf::new();
    let reckoned = |rows: u32, kind: Purpose| Ok(Rung { rows, tokens: 4096 }.needs(kind));
    shelf.package("embedding")?;
    assert_eq!(shelf.need("embedding"), Ok(0));
    shelf.sized("embedding", 4)?;
    assert_eq!(shelf.need("embedding"), reckoned(4, Purpose::Embedding));
    shelf.sized("embedding", 32)?;
    shelf.sized("embedding", 16)?;
    assert_eq!(shelf.need("embedding"), reckoned(32, Purpose::Embedding));
    shelf.tried("embedding", 4, 1_000)?;
    assert_eq!(shelf.need("embedding"), reckoned(32, Purpose::Embedding));
    shelf.tried("embedding", 32, 5_000)?;
    assert_eq!(shelf.need("embedding"), Ok(5_000 * MEBIBYTE));
    shelf.package("ranking")?;
    shelf.sized("ranking", 100)?;
    shelf.sized("ranking", 20)?;
    assert_eq!(shelf.need("ranking"), reckoned(20, Purpose::Ranking));
    Ok(())
}

#[test]
fn a_reader_needs_what_its_largest_set_was_measured_at_or_at_least_what_its_plans_hold() -> Tested {
    let shelf = Shelf::new();
    shelf.package("reading")?;
    shelf.lay("reading", "1x64/step/engine.plan", &[0; 300])?;
    shelf.lay("reading", "1x64/sight/engine.plan", &[0; 200])?;
    shelf.lay("reading", "1x64/step/context.onnx", &[0; 9_000])?;
    assert_eq!(shelf.need("reading"), Ok(500));
    shelf.lay("reading", "2x64/step/engine.plan", &[0; 400])?;
    assert_eq!(shelf.need("reading"), Ok(500));
    shelf.lay("reading", "2x64/trial.json", EngineTrial { mebibytes: 2, tokens_a_second: 1 }.written().as_bytes())?;
    assert_eq!(shelf.need("reading"), Ok(2 * MEBIBYTE));
    shelf.lay("reading", "rtx/step/engine.plan", &[0; 9])?;
    shelf.package("layout")?;
    shelf.lay("layout", "1x640/engine.plan", &[0; 70])?;
    assert_eq!([shelf.need("reading"), shelf.need("layout")], [Ok(2 * MEBIBYTE), Ok(70)]);
    Ok(())
}

#[test]
fn a_need_that_a_record_does_not_tell_is_refused_with_the_record_s_fault() -> Tested {
    let shelf = Shelf::new();
    assert!(shelf.need("absent").is_err_and(|said| said.contains("package.json")), "{:?}", shelf.need("absent"));
    shelf.package("embedding")?;
    shelf.sized("embedding", 4)?;
    shelf.lay("embedding", "4x4096/trial.json", b"{}")?;
    let said = shelf.need("embedding");
    assert!(said.as_ref().is_err_and(|said| said.contains("lacks `mebibytes`")), "{said:?}");
    Ok(())
}
