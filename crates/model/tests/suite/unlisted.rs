use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::libraries::ModelRoute;
use sift_model::priced::{DevicePriced, FormPriced, ModelPriced, PricedFor, priced};
use sift_model::unfit::Unfit;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

use crate::parts::Tested;

const CARD: &str = "Fictional GPU 9000";
const BUILT: &str = "fictional-gpu-9000-1.0";
const NOWHERE: &str = "no-package-lies-here";

fn still() -> Arc<dyn Clock> {
    Arc::new(Still::default())
}

fn priced_of(files: &dyn Files, package: &str, kind: ModelKind, card: Option<&str>) -> Result<ModelPriced, Unfit> {
    let model =
        PricedFor { package: Path::new(package), name: ContentHash::of(b"package"), kind, rows: 4, longest: 4096 };
    let device =
        DevicePriced { card, number: 0, libraries: None, driver: "", routes: &[ModelRoute::TensorRt], threads: 2 };
    priced(files, &model, device, Deadline::within(still().as_ref(), Duration::from_secs(60)))
}

#[test]
fn a_package_that_is_not_there_has_no_engine_on_a_card_and_no_graph_for_the_processor() -> Tested {
    let files = Disk::from(still());
    assert_eq!(priced_of(&files, NOWHERE, ModelKind::Layout, Some(CARD))?.forms, []);
    let bare = FormPriced {
        form: ModelForm::Graph { threads: 2 },
        size: 8,
        bytes: 0,
        each: 1.0,
        load: Duration::from_secs(6),
        preparing: Duration::ZERO,
    };
    assert_eq!(priced_of(&files, NOWHERE, ModelKind::Layout, None)?.forms, [bare]);
    let refused = priced_of(&files, NOWHERE, ModelKind::Embedding, None);
    let what = "holds no graph on this machine, which keeps only what the engine reads of the model".to_owned();
    assert_eq!(refused.err(), Some(Unfit::Part { file: "graphs.cpu".to_owned(), what }));
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_listed_is_told_as_unreadable_on_a_card_and_on_the_processor() {
    let files = Memory::from(still());
    files.faults.crash_at(0);
    let broken = files.write(Path::new("package/package.json"), b"{}");
    assert_eq!(broken.map_err(|failure| failure.to_string()).map_err(|said| said.contains("crashed")), Err(true));
    for (card, listed) in [(Some(CARD), "engines"), (None, "graphs.cpu")] {
        let path = Path::new("package").join(listed);
        let why = Failure::Refused { path, reason: "the process crashed".to_owned() };
        let refused = priced_of(&files, "package", ModelKind::Layout, card);
        assert_eq!(refused.err(), Some(Unfit::Unreadable(why)), "{listed}");
    }
}

#[test]
fn a_part_of_an_engine_without_a_plan_and_a_listed_folder_with_a_dot_add_no_bytes() -> Tested {
    let files = Memory::from(still());
    let rung = format!("package/engines/{BUILT}/1x4096");
    files.write(Path::new(&format!("{rung}/engine.json")), b"{\"rows\":1,\"tokens\":4096}")?;
    files.write(Path::new(&format!("{rung}/step/engine.plan")), &[0; 33])?;
    files.write(Path::new("package/graphs.cpu/model.onnx"), &[0; 5])?;
    files.write(Path::new("package/graphs.cpu/old.parts/inner"), &[0; 900])?;
    let carded = priced_of(&files, "package", ModelKind::Lines, Some(CARD))?.forms;
    assert_eq!(carded.iter().map(|form| form.bytes).collect::<Vec<_>>(), [33]);
    let processor = priced_of(&files, "package", ModelKind::Lines, None)?.forms;
    assert_eq!(processor.iter().map(|form| form.bytes).collect::<Vec<_>>(), [5]);
    Ok(())
}
