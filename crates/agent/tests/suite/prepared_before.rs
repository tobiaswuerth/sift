use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_agent::known::{DeviceRead, Pricer};
use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_model::libraries::ModelRoute;
use sift_model::package::{PackageWords, Trust};
use sift_model::prepared_record::{PreparedFor, PreparedRecord, PreparingDone, libraries_hash};
use sift_model::prepared_shapes::{ShapesAsked, row_shapes, shapes_hash};
use sift_model::rung::Rung;
use sift_plan::hosting::DevicePlace;
use sift_proto::asks::PackageAt;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::files::{Files, clear};
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, refuse_a_read};
use sift_testkit::tiny::tokenizer;

use crate::devices::{PROVIDERS, RECIPE, RUNTIME, memory, pricing};
use crate::rig::{CARD, CPU, device, package};

type Tested = Result<(), Box<dyn std::error::Error>>;

const TOOK: Duration = Duration::from_secs(40);

struct Before {
    files: Arc<Memory>,
    package: PackageAt,
    card: DeviceRead,
}

fn deadline() -> Deadline {
    Deadline::within(&Still::default(), Duration::from_secs(60))
}

impl Before {
    fn laid(kind: ModelKind, graph: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let (files, named, card) = (Arc::new(memory()), package(1, kind), device(CARD, 1 << 40, 1 << 40));
        let package = PackageAt { folder: named.hash.to_string(), ..named };
        files.write(&Path::new(&package.folder).join(graph), &[0; 100])?;
        files.write(Path::new(RUNTIME), b"a runtime")?;
        Ok(Self { files, package, card })
    }

    fn record(&self, shapes: ContentHash) -> Tested {
        let (files, card, deadline) = (self.files.as_ref(), &self.card, deadline());
        let engines = Path::new(&self.package.folder).join("engines/rtx");
        let place = engines.join(sift_model::engines::gpu_folder(&card.name)).join("0");
        files.write(&place.join("rows/context.onnx"), b"a context")?;
        let made_for = PreparedFor {
            device: format!("{} with the driver {}", card.name, card.driver),
            libraries: libraries_hash(files, Path::new(RUNTIME), Path::new(PROVIDERS), deadline)?,
            package: self.package.hash,
            shapes,
        };
        let done = PreparingDone { made_for, took: TOOK };
        Ok(PreparedRecord::of(files, &place, done, deadline)?.keep(files, &place)?)
    }

    fn prepared() -> Result<Self, Box<dyn std::error::Error>> {
        let before = Self::laid(ModelKind::Embedding, "graphs.gpu/weights.safetensors")?;
        let (files, folder) = (before.files.as_ref(), PathBuf::from(&before.package.folder));
        files.write(&folder.join("package.json"), RECIPE.as_bytes())?;
        files.write(&folder.join("tokenizer.json"), tokenizer().as_bytes())?;
        files.write(&folder.join("graphs.cpu/weights.safetensors"), &[0; 100])?;
        let words = PackageWords::open(files, &folder, Trust::Name, deadline())?;
        let formula = words.formula();
        let most = Rung { rows: formula.most_rows(), tokens: formula.longest_row() };
        let ShapesAsked { parts, ahead } = row_shapes(formula.kind, most);
        before.record(shapes_hash(&parts, &ahead))?;
        Ok(before)
    }

    fn pricer(&self) -> Box<dyn Pricer> {
        let files: Arc<dyn Files> = Arc::<Memory>::clone(&self.files);
        Box::new(pricing(files, ModelRoute::Rtx))
    }

    fn left(&self, pricer: &dyn Pricer) -> Result<Vec<Duration>, Box<dyn std::error::Error>> {
        let forms = pricer.priced(&self.package, &self.card)?.forms;
        Ok(forms.into_iter().map(|form| form.preparing).collect())
    }
}

#[test]
fn a_form_is_to_be_prepared_again_once_the_libraries_that_prepared_it_are_others() -> Tested {
    let before = Before::prepared()?;
    assert_eq!(before.left(before.pricer().as_ref())?, [Duration::ZERO]);
    clear(before.files.as_ref(), Path::new(RUNTIME))?;
    before.files.write(Path::new(RUNTIME), b"a later runtime")?;
    assert_eq!(before.left(before.pricer().as_ref())?, [TOOK]);
    Ok(())
}

#[test]
fn a_page_model_has_none_of_its_words_read_and_is_priced_by_the_libraries_that_prepared_it() -> Tested {
    let before = Before::laid(ModelKind::Reading, "graphs.gpu/decoder.onnx")?;
    before.record(ContentHash::of(b"the shapes its worker knows"))?;
    assert_eq!(before.left(before.pricer().as_ref())?, [Duration::ZERO]);
    clear(before.files.as_ref(), Path::new(RUNTIME))?;
    before.files.write(Path::new(RUNTIME), b"a later runtime")?;
    assert_eq!(before.left(before.pricer().as_ref())?, [TOOK]);
    Ok(())
}

#[test]
fn a_card_is_priced_with_the_place_of_its_own_number() -> Tested {
    let before = Before::prepared()?;
    let second = DeviceRead { place: DevicePlace::Card(1), ..before.card.clone() };
    let forms = before.pricer().priced(&before.package, &second)?.forms;
    let places = forms.iter().filter_map(|form| match &form.form {
        ModelForm::Prepared { folder, .. } => Path::new(folder).file_name(),
        ModelForm::Engine { .. } | ModelForm::Graph { .. } => None,
    });
    assert_eq!(places.collect::<Vec<_>>(), ["1"]);
    Ok(())
}

#[test]
fn the_libraries_are_read_once_for_all_packages() -> Tested {
    let before = Before::prepared()?;
    let pricer = before.pricer();
    assert_eq!(before.left(pricer.as_ref())?, [Duration::ZERO]);
    refuse_a_read(&before.files.faults, RUNTIME);
    assert_eq!(before.left(pricer.as_ref())?, [Duration::ZERO]);
    Ok(())
}

#[test]
fn libraries_that_cannot_be_read_leave_the_model_to_the_processor() -> Tested {
    let before = Before::prepared()?;
    refuse_a_read(&before.files.faults, RUNTIME);
    let opened = before.pricer().opening(&before.package).ok_or("not opened")?()?;
    let refused = opened.priced(&before.package, &before.card).err().map(|unfit| unfit.to_string());
    assert_eq!(refused.map(|said| said.contains(RUNTIME)), Some(true));
    let processor = opened.priced(&before.package, &device(CPU, 1 << 40, 1 << 40))?;
    assert_eq!(processor.forms.len(), 1);
    Ok(())
}
