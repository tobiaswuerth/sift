use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sift_agent::workers::WorkerWires;
use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelCall};
use sift_proto::stream::send;
use sift_proto::worker::{ModelForm, ModelKind, ModelLoad, VERSION, WorkerNews, WorkerOrder, WorkerSign};
use sift_testkit::programs::{CONVERT_WORKER, MODEL_WORKER, WorkerTalk};
use sift_testkit::runtime::library;
use sift_testkit::tiny::{TinyModel, packaged};
use tempfile::tempdir;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn file(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn put(folder: &Path, name: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join(file(name));
    fs::write(&path, b"a program")?;
    Ok(path)
}

#[test]
fn a_program_the_gate_names_is_taken_before_the_one_beside_the_tests() -> Tested {
    let folder = tempdir()?;
    let tests = folder.path().join("target/debug/build/one/0123/out").join(file("suite"));
    let named = put(&folder.path().join("elsewhere"), "sift-model")?;
    let beside = put(&folder.path().join("target/debug"), "sift-model")?;
    assert_eq!(MODEL_WORKER.located(Some(&named), &tests)?, named);
    assert_eq!(MODEL_WORKER.located(None, &tests)?, beside);
    assert_eq!(MODEL_WORKER.located(Some(&folder.path().join("gone")), &tests)?, beside);
    Ok(())
}

#[test]
fn a_program_that_lies_nowhere_near_says_which_command_builds_it() -> Tested {
    let folder = tempdir()?;
    put(&folder.path().join("target/debug"), "sift-model")?;
    let tests = folder.path().join("target/debug/build/one/0123/out").join(file("suite"));
    let other = CONVERT_WORKER.located(None, &tests).err().map(|unbuilt| unbuilt.to_string());
    let convert = "sift-convert is not built: run `cargo build --locked -p sift-convert --bin sift-convert`, or name \
                   the program by SIFT_TEST_CONVERT";
    assert_eq!(other.as_deref(), Some(convert));
    let far = folder.path().join("target/debug/one/two/three/four/five/six").join(file("suite"));
    let distant = MODEL_WORKER.located(None, &far).err().map(|unbuilt| unbuilt.to_string());
    let model = "sift-model is not built: run `cargo build --locked -p sift-infer --bin sift-model`, or name the \
                 program by SIFT_TEST_MODEL";
    assert_eq!(distant.as_deref(), Some(model));
    Ok(())
}

#[test]
fn the_signs_of_a_worker_are_passed_over_until_it_says_more_or_ends() -> Tested {
    let mut said = Vec::new();
    for news in [WorkerNews::Sign(WorkerSign::default()), WorkerNews::Greeted { version: VERSION }] {
        send(&mut said, &news)?;
    }
    let (to, from) = (Box::new(io::sink()), Box::new(io::Cursor::new(said)));
    let mut talk = WorkerTalk::over(WorkerWires { to, from, end: Box::new(|_| {}), worked: Box::new(|| None) });
    assert_eq!(talk.hear()?, Some(WorkerNews::Greeted { version: VERSION }));
    assert_eq!(talk.hear()?, None);
    Ok(())
}

#[test]
fn the_real_model_worker_is_started_without_a_command_and_answers_a_call() -> Tested {
    let folder = tempdir()?;
    let package = packaged(folder.path(), TinyModel::Qwen3)?;
    let runtime = library().ok_or("a runtime")?;
    let mut talk = WorkerTalk::started(&MODEL_WORKER.found()?, runtime.parent())?;
    talk.tell(&WorkerOrder::Hello { version: VERSION })?;
    assert_eq!(talk.hear()?, Some(WorkerNews::Greeted { version: VERSION }));
    let load = ModelLoad {
        model: 1,
        kind: ModelKind::Embedding,
        package: package.to_str().ok_or("a path")?.to_owned(),
        form: ModelForm::Graph { threads: 1 },
        size: 1,
    };
    talk.tell(&WorkerOrder::Load(load))?;
    let loaded = talk.hear()?;
    assert!(matches!(loaded, Some(WorkerNews::Loaded { model: 1, .. })), "{loaded:?}");
    let head = CallHead { id: 5, model: 1, search: false };
    talk.tell(&WorkerOrder::Call(ModelCall { head, work: CallWork::Encode { rows: vec![vec![1, 3, 2]] } }))?;
    match talk.hear()? {
        Some(WorkerNews::Answer(answer)) => {
            assert!(matches!(answer.work, AnswerWork::Vectors { width: 16, ref values } if values.len() == 16));
            assert_eq!(answer.id, 5);
            Ok(())
        }
        other => Err(format!("{other:?}").into()),
    }
}
