use std::cell::Cell;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use sift_agent::devices::{DeviceReader, DriverReader, SystemMemory, card_listed};
use sift_agent::grouping::group_of;
use sift_agent::known::{DeviceRead, Pricer, WorkerKey};
use sift_agent::pricing::{CompilersAt, PackagePricer};
use sift_agent::workers::{ProgramStarter, WorkerStarter};
use sift_core::time::Clock;
use sift_model::libraries::ModelRoute;
use sift_plan::hosting::DevicePlace;
use sift_proto::asks::PackageAt;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::tiny::tokenizer;

use crate::rig::{CARD, CPU, DRIVER, Tariff, card_and_processor, joined_with, package, start, worker};

fn listed(number: u32, name: &str, total: u64, free: u64) -> DeviceRead {
    let (total, free) = (total << 20, free << 20);
    DeviceRead { place: DevicePlace::Card(number), name: name.to_owned(), driver: DRIVER.to_owned(), total, free }
}

#[test]
fn a_drivers_line_is_a_card_with_its_memory_in_bytes() {
    assert_eq!(
        card_listed("0, 24564, 23000, 610.5, Example Card 9"),
        Some(listed(0, "Example Card 9", 24_564, 23_000))
    );
}

#[test]
fn a_name_with_commas_and_padding_is_kept_whole() {
    assert_eq!(card_listed(" 1 ,8192,0,  610.5 ,  Example, Rev. B  "), Some(listed(1, "Example, Rev. B", 8_192, 0)));
}

#[test]
fn a_line_at_the_bounds_of_the_numbers_is_read() {
    let line = format!("{}, 0, 0, 610.5, x", u32::MAX);
    assert_eq!(card_listed(&line), Some(listed(u32::MAX, "x", 0, 0)));
    let most = u64::MAX >> 20;
    assert_eq!(card_listed(&format!("0, {most}, {most}, 610.5, x")), Some(listed(0, "x", most, most)));
}

#[test]
fn a_malformed_line_is_no_card() {
    let past_cards = format!("{}, 1, 1, 610.5, x", u64::from(u32::MAX) + 1);
    let past_bytes = format!("0, {}, 1, 610.5, x", (u64::MAX >> 20) + 1);
    let past_free = format!("0, 1, {}, 610.5, x", (u64::MAX >> 20) + 1);
    let lines = [
        "",
        "0",
        "0, 8192",
        "0, 8192, 100",
        "0, 8192, 100, 610.5",
        "x, 8192, 100, 610.5, name",
        "-1, 8192, 100, 610.5, name",
        "0, [N/A], 100, 610.5, name",
        "0, 8192, 1.5, 610.5, name",
        "index, memory.total [MiB], memory.free [MiB], driver_version, name",
        &past_cards,
        &past_bytes,
        &past_free,
    ];
    for line in lines {
        assert_eq!(card_listed(line), None, "{line:?}");
    }
}

fn reader(memory: Option<SystemMemory>) -> DriverReader {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    DriverReader::new(Vec::new(), Box::new(move || memory), clock)
}

fn processor(total: u64, free: u64) -> DeviceRead {
    DeviceRead { place: DevicePlace::Processor, name: "the processor".to_owned(), driver: String::new(), total, free }
}

#[test]
fn a_machine_without_a_driver_reads_its_processor_and_memory() {
    let memory = SystemMemory { total: 1_000, free: 400 };
    assert_eq!(reader(Some(memory)).read().devices, [processor(1_000, 400)]);
}

#[test]
fn a_memory_that_cannot_be_read_is_taken_as_half_of_all_numbers() {
    assert_eq!(reader(None).read().devices, [processor(u64::MAX >> 1, u64::MAX >> 1)]);
}

pub(crate) fn pricing(files: Arc<dyn Files>, route: ModelRoute) -> PackagePricer {
    let compilers = Arc::new(CompilersAt::new(PathBuf::from(RUNTIME), PathBuf::from(PROVIDERS)));
    PackagePricer { files, clock: Arc::new(Still::default()), threads: 2, routes: vec![route], compilers }
}

fn pricer(files: Memory) -> PackagePricer {
    pricing(Arc::new(files), ModelRoute::TensorRt)
}

pub(crate) fn memory() -> Memory {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    Memory::from(clock)
}

#[test]
fn a_rowed_package_whose_words_are_not_there_cannot_be_priced() {
    let pricer = pricer(memory());
    for kind in [ModelKind::Embedding, ModelKind::Ranking] {
        let outcome = pricer.priced(&package(1, kind), &processor(1_000, 1_000));
        assert_eq!(outcome.ok().map(|list| list.forms.len()), None);
    }
}

#[test]
fn a_worker_program_that_is_not_there_cannot_be_started() {
    let starter = ProgramStarter {
        program: PathBuf::from("no-such-folder").join("sift-model"),
        runtime: None,
        libraries: None,
        checks: None,
        searched: None,
        clock: Arc::new(Still::default()),
    };
    let at = WorkerKey {
        group: group_of(ModelKind::Reading, &ModelForm::Graph { threads: 1 }),
        device: processor(1, 1).id(),
    };
    assert_eq!(starter.start(at).err().map(|error| error.kind()), Some(ErrorKind::Other));
}

pub(crate) const RUNTIME: &str = "libraries/runtime";
pub(crate) const PROVIDERS: &str = "libraries";
pub(crate) const RECIPE: &str = "{\"kind\":\"embedding\",\"width\":4,\"most_tokens\":512,\"vocabulary\":4096,\"query\":\"\",\
    \"passage\":\"\",\"inputs\":[\"input_ids\",\"attention_mask\"],\"output\":\"embedding\",\
    \"files\":{\"tokenizer\":\"tokenizer.json\",\"reference\":\"reference.bin\",\
    \"gpu\":{\"graph\":\"graphs.gpu/model.onnx\",\"weights\":\"graphs.gpu/weights.safetensors\"},\
    \"cpu\":{\"graph\":\"graphs.cpu/model.onnx\",\"weights\":\"graphs.cpu/weights.safetensors\"}},\
    \"cosine\":0.5}";

fn forms_of(priced: Result<sift_model::priced::ModelPriced, sift_model::unfit::Unfit>) -> Option<Vec<ModelForm>> {
    Some(priced.ok()?.forms.into_iter().map(|form| form.form).collect())
}

#[test]
fn a_rowed_package_is_priced_by_its_recipe_on_a_card_and_on_the_processor() -> Result<(), Failure> {
    let files = memory();
    let named = package(1, ModelKind::Embedding);
    let at = PackageAt { folder: named.hash.to_string(), ..named };
    let folder = PathBuf::from(&at.folder);
    files.write(&folder.join("package.json"), RECIPE.as_bytes())?;
    files.write(&folder.join("tokenizer.json"), tokenizer().as_bytes())?;
    files.write(&folder.join("graphs.cpu").join("weights.safetensors"), &[0; 100])?;
    files.write(&folder.join("graphs.gpu").join("model.onnx"), &[0; 10])?;
    let pricer = pricing(Arc::new(files), ModelRoute::Rtx);
    let card = listed(0, "Example Card", 1_000, 1_000);
    let folder = folder.join("engines").join("rtx").join("example-card").join("0").to_string_lossy().into_owned();
    let device = "Example Card with the driver 610.5".to_owned();
    assert_eq!(forms_of(pricer.priced(&at, &card)), Some(vec![ModelForm::Prepared { folder, device }]));
    let processor = processor(1_000, 1_000);
    assert_eq!(forms_of(pricer.priced(&at, &processor)), Some(vec![ModelForm::Graph { threads: 2 }]));
    Ok(())
}

#[test]
fn a_search_from_idle_loads_the_model_on_the_free_card_whose_engine_is_read_sooner_than_the_processors_graph()
-> Result<(), Failure> {
    let files = memory();
    let named = package(1, ModelKind::Embedding);
    let at = PackageAt { folder: named.hash.to_string(), ..named };
    let folder = PathBuf::from(&at.folder);
    files.write(&folder.join("package.json"), RECIPE.as_bytes())?;
    files.write(&folder.join("tokenizer.json"), tokenizer().as_bytes())?;
    files.write(&folder.join("graphs.cpu").join("weights.safetensors"), &vec![0; 2 << 20])?;
    let engine = folder.join("engines").join("card-0-1.0").join("4x512");
    files.write(&engine.join("engine.json"), b"{\"rows\":4,\"tokens\":512}")?;
    files.write(&engine.join("engine.plan"), &vec![0; 1 << 20])?;
    let pricer = pricer(files);
    let real = Tariff(Box::new(move |package, device| pricer.priced(package, device)));
    let mut rig = joined_with(card_and_processor(), real);
    rig.uses(1, 7, &at);
    let ordered = rig.sought(1, &[7]);
    let started = [CARD, CPU].map(|place| ordered.contains(&start(worker(ModelKind::Embedding, place))));
    assert_eq!(started, [true, false], "{ordered:?}");
    Ok(())
}

#[test]
fn a_paged_package_is_priced_without_reading_a_recipe() -> Result<(), Failure> {
    let files = memory();
    let at = package(1, ModelKind::Layout);
    files.write(&PathBuf::from(&at.folder).join("graphs.cpu").join("model.onnx"), &[0; 100])?;
    let priced = pricer(files).priced(&at, &processor(1_000, 1_000));
    assert_eq!(forms_of(priced), Some(vec![ModelForm::Graph { threads: 2 }]));
    Ok(())
}

#[test]
fn a_reading_that_fails_after_one_that_did_not_keeps_the_memory_last_read() {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let once = Cell::new(Some(SystemMemory { total: 1_000, free: 400 }));
    let mut reader = DriverReader::new(Vec::new(), Box::new(move || once.take()), clock);
    assert_eq!([reader.read().devices, reader.read().devices], [[processor(1_000, 400)], [processor(1_000, 400)]]);
}
