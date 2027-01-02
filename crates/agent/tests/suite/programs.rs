use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_agent::grouping::group_of;
use sift_agent::known::{MOST_MODELS, WorkerKey};
use sift_agent::workers::{ProgramStarter, WorkerLeave, WorkerStarter, WorkerWires};
use sift_model::checks::MOST_CHECK_RECORDS;
use sift_plan::hosting::DevicePlace;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_testkit::clock::Counting;

use crate::rig::{CPU, worker};

const THIRD_CARD: DevicePlace = DevicePlace::Card(3);

#[cfg(windows)]
const TELLS: [&str; 2] = ["tells.cmd", "@echo [%*]\r\n@echo %CUDA_VISIBLE_DEVICES%\r\n"];

#[cfg(unix)]
const TELLS: [&str; 2] = ["tells", "#!/bin/sh\necho \"[$*]\"\necho \"$CUDA_VISIBLE_DEVICES\"\n"];

#[cfg(windows)]
const WAITS: [&str; 2] = ["waits.cmd", "@set /p order=\r\n@echo %order%\r\n"];

#[cfg(unix)]
const WAITS: [&str; 2] = ["waits", "#!/bin/sh\nread order\necho \"$order\"\n"];

#[cfg(windows)]
fn allow(place: &Path) -> io::Result<()> {
    fs::metadata(place).map(drop)
}

#[cfg(unix)]
fn allow(place: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(place, fs::Permissions::from_mode(0o755))
}

#[cfg(windows)]
const NARROWED: [&str; 2] = ["narrowed.cmd", "@echo [%NVIDIA_TF32_OVERRIDE%]\r\n"];

#[cfg(unix)]
const NARROWED: [&str; 2] = ["narrowed", "#!/bin/sh\necho \"[$NVIDIA_TF32_OVERRIDE]\"\n"];

fn written(folder: &Path, script: [&str; 2]) -> io::Result<PathBuf> {
    let [name, text] = script;
    let place = folder.join(name);
    fs::write(&place, text)?;
    allow(&place)?;
    Ok(place)
}

fn starter(program: PathBuf) -> ProgramStarter {
    let clock = Arc::new(Counting::default());
    ProgramStarter { program, runtime: None, libraries: None, checks: None, searched: None, clock }
}

fn said(mut wires: WorkerWires) -> io::Result<Vec<String>> {
    let mut output = String::new();
    wires.from.read_to_string(&mut output)?;
    (wires.end)(WorkerLeave::InOrder);
    Ok(output.lines().map(str::to_owned).collect())
}

#[test]
fn a_worker_program_is_told_its_folders_and_sees_only_the_card_it_is_for() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let told = ProgramStarter {
        runtime: Some(PathBuf::from("the-runtime")),
        libraries: Some(PathBuf::from("the-libraries")),
        checks: Some(PathBuf::from("the-checks")),
        ..starter(written(folder.path(), TELLS)?)
    };
    let lines = said(told.start(worker(ModelKind::Reading, THIRD_CARD))?)?;
    assert_eq!(lines, ["[--runtime the-runtime --libraries the-libraries --checks the-checks]", "3"]);
    Ok(())
}

#[test]
fn a_worker_program_for_the_processor_sees_no_card() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let bare = starter(written(folder.path(), TELLS)?);
    assert_eq!(said(bare.start(worker(ModelKind::Reading, CPU))?)?, ["[]", "-1"]);
    Ok(())
}

#[test]
fn a_worker_of_prepared_page_models_computes_in_whole_floats_and_any_other_as_its_starter_does() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let starter = starter(written(folder.path(), NARROWED)?);
    let device = worker(ModelKind::Reading, THIRD_CARD).device;
    let told = |kind: ModelKind, form: &ModelForm| {
        let told = said(starter.start(WorkerKey { group: group_of(kind, form), device })?)?;
        Ok::<String, io::Error>(told.concat())
    };
    let prepared = ModelForm::Prepared { folder: String::new(), device: String::new() };
    let inherited = format!("[{}]", std::env::var("NVIDIA_TF32_OVERRIDE").unwrap_or_default());
    for kind in [ModelKind::Layout, ModelKind::Lines, ModelKind::Reading, ModelKind::Describing] {
        assert_eq!(told(kind, &prepared)?, "[0]", "{kind:?}");
        assert_eq!(told(kind, &ModelForm::Engine { folder: String::new() })?, inherited, "{kind:?}");
    }
    for kind in [ModelKind::Embedding, ModelKind::Ranking] {
        assert_eq!(told(kind, &prepared)?, inherited, "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_worker_program_that_is_ended_at_once_is_gone_though_it_still_waits_for_an_order() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let WorkerWires { to, mut from, mut end, .. } =
        starter(written(folder.path(), WAITS)?).start(worker(ModelKind::Reading, CPU))?;
    end(WorkerLeave::AtOnce);
    let mut output = String::new();
    from.read_to_string(&mut output)?;
    assert_eq!(output, "");
    drop(to);
    Ok(())
}

#[test]
fn a_record_of_a_check_is_kept_for_as_many_packages_as_the_agent_knows_models() {
    assert_eq!(MOST_CHECK_RECORDS, MOST_MODELS);
}
