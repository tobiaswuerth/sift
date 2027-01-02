use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::prepared_parts::row_parts;
use sift_infer::session::provider::RtxProvider;
use sift_model::libraries::ModelRoute;
use sift_model::package::Package;
use sift_model::prepared_record::{PreparedFor, PreparedRecord, PreparingDone, libraries_hash};
use sift_model::supplied::supplied;
use sift_proto::worker::{ModelKind, WorkerNews};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::runtime::{library, shared};
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::graph;
use crate::rig::{model, model_folder};
use crate::routes::RTX_PROVIDER;
use crate::talk::{HELD, Talk, loading};
use crate::worker::{CARD_NAMED, place_under, prepared_under, with_libraries};

const BEING_MADE: &str = "what had been prepared of it for this device was being made anew: ";

fn provider() -> Arc<RtxProvider> {
    Arc::new(RtxProvider::default())
}

struct Recorded<'a> {
    package: &'a Package,
    folder: PathBuf,
    libraries: &'a Path,
}

impl Recorded<'_> {
    fn prepared(&self, device: &str) -> Result<PathBuf, Box<dyn Error>> {
        let place = place_under(&self.folder, "rows");
        fs::create_dir_all(&place)?;
        let context = place.join("context.onnx");
        fs::write(&context, graph::pooled()?)?;
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let (files, deadline) =
            (Disk::from(Arc::clone(&clock)), Deadline::within(clock.as_ref(), Duration::from_secs(60)));
        let (folder, runtime) = (place.parent().ok_or("no place")?, library().ok_or("no runtime")?);
        let made_for = PreparedFor {
            device: device.to_owned(),
            libraries: libraries_hash(&files, &runtime, self.libraries, deadline)?,
            package: self.package.name(),
            shapes: row_parts(self.package.formula(), folder).shapes(),
        };
        PreparedRecord::of(&files, folder, PreparingDone { made_for, took: Duration::from_secs(1) }, deadline)?
            .keep(&files, folder)?;
        Ok(context)
    }

    fn made_anew(&self, talk: &mut Talk) -> Result<Option<String>, Box<dyn Error>> {
        let form = prepared_under(&self.folder);
        let answered = talk.asked(&loading(HELD, ModelKind::Embedding, &self.folder, form, 0))?;
        let WorkerNews::Failed { reason, .. } = answered else { return Err("not failed".into()) };
        Ok(reason.split_once(BEING_MADE).map(|(_, why)| why.to_owned()))
    }
}

#[test]
fn what_was_prepared_stays_while_its_device_and_libraries_are_the_same_and_is_cleared_once_one_is_another() -> Tested {
    let (root, package, _loaded) = model(TinyModel::Qwen3)?;
    let libraries = tempfile::tempdir()?;
    fs::write(libraries.path().join(RTX_PROVIDER), b"no library")?;
    let recorded = Recorded { package: &package, folder: model_folder(&root, &package), libraries: libraries.path() };
    let mut talk = with_libraries(libraries.path(), libraries.path())?;
    let context = recorded.prepared(CARD_NAMED)?;
    assert_eq!((recorded.made_anew(&mut talk)?, context.exists()), (None, true));
    recorded.prepared("Fictional GPU 9000 with the driver 500.1")?;
    let why = format!("it had been prepared for Fictional GPU 9000 with the driver 500.1, and this is {CARD_NAMED}");
    assert_eq!((recorded.made_anew(&mut talk)?, context.exists()), (Some(why), false));
    recorded.prepared(CARD_NAMED)?;
    let needed = supplied(ModelRoute::Rtx).ok_or("no libraries")?.kinds().concat();
    let other = needed.iter().find(|needed| needed.library.name != RTX_PROVIDER).ok_or("no other library")?;
    fs::write(libraries.path().join(other.library.name), b"a later version")?;
    assert_eq!((recorded.made_anew(&mut talk)?, context.exists()), (None, true));
    let mut after = with_libraries(libraries.path(), libraries.path())?;
    let later = "it had been prepared by other versions of the libraries that run it".to_owned();
    assert_eq!((recorded.made_anew(&mut after)?, context.exists()), (Some(later), false));
    Ok(())
}

#[test]
fn a_runtime_with_other_providers_names_other_libraries_though_it_is_a_copy_of_one_that_named_its_own() -> Tested {
    let (bare, provided) = (tempfile::tempdir()?, tempfile::tempdir()?);
    fs::write(provided.path().join(RTX_PROVIDER), b"a provider")?;
    let clock = Still::default();
    let deadline = Deadline::within(&clock, Duration::from_secs(60));
    let before = shared()?.provided(bare.path(), provider());
    let named = before.libraries(deadline)?;
    let after = before.provided(provided.path(), provider()).libraries(deadline)?;
    assert_eq!((after == named, before.libraries(deadline)? == named), (false, true));
    Ok(())
}
