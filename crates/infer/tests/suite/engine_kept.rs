use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::time::Deadline;
use sift_infer::pack::{BuiltEngine, EngineWanted, PackFault, build_engine};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::lock::Lock;
use sift_testkit::tiny::TinyModel;
use tempfile::TempDir;

use crate::Tested;
use crate::engine::{change_mode, compile, folder_of, whole_box};
use crate::faulty::{Faulty, Step};
use crate::rig::{OPEN_WAIT, Packed, packed};

const ENGINE_FILE: &str = "engine.plan";
const CONTEXT_FILE: &str = "context.onnx";
const OLD: &[u8] = b"an engine built before";

struct Yard {
    cache: Packed,
    tools: TempDir,
    builder: PathBuf,
    package: PathBuf,
}

impl Yard {
    fn with(mode: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let cache = packed(TinyModel::Qwen3)?;
        let package = folder_of(&cache.package, &cache);
        let tools = tempfile::tempdir()?;
        let builder = compile(tools.path(), mode)?;
        Ok(Self { cache, tools, builder, package })
    }

    fn refusal(&self) -> Result<String, Box<dyn std::error::Error>> {
        let refused = sift_infer::pack::engine(&self.package, &self.builder).err();
        Ok(refused.ok_or("the engine was built")?.to_string())
    }

    fn built_where(&self, refused: Step) -> Result<BuiltEngine, PackFault> {
        let clock: Arc<SystemClock> = Arc::new(SystemClock::default());
        let disk = Disk::from(Arc::clone(&clock));
        let files = Faulty { inner: &disk, refused };
        let deadline = Deadline::within(clock.as_ref(), OPEN_WAIT);
        let wanted = EngineWanted { package: &self.package, builder: &self.builder, rows: None };
        build_engine(&files, clock.as_ref(), deadline, &wanted)
    }

    fn refusal_where(&self, refused: Step) -> Result<String, Box<dyn std::error::Error>> {
        Ok(self.built_where(refused).err().ok_or("the engine was built")?.to_string())
    }

    fn building(&self) -> PathBuf {
        self.package.join("engines").join(".building")
    }

    fn old_engine(&self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let gpu = self.package.join("engines").join("nvidia-geforce-rtx-4090-10.16.1");
        let folder = gpu.join(whole_box(&self.cache.package));
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(ENGINE_FILE), OLD)?;
        fs::write(folder.join(CONTEXT_FILE), OLD)?;
        Ok(folder)
    }
}

#[test]
fn an_engine_that_works_is_replaced_by_a_new_one_and_kept_where_that_cannot_be_put_in_its_place() -> Tested {
    let yard = Yard::with("ok")?;
    let folder = yard.old_engine()?;
    let said = yard.refusal_where(Step::Rename)?;
    assert!(said.contains(ENGINE_FILE), "{said}");
    assert_eq!((fs::read(folder.join(ENGINE_FILE))?, fs::read(folder.join(CONTEXT_FILE))?), (OLD.into(), OLD.into()));
    let built = sift_infer::pack::engine(&yard.package, &yard.builder)?;
    assert_eq!(built.folder, folder);
    assert_eq!(fs::read(built.engine)?, b"engine bytes");
    assert_ne!(fs::read(built.context)?, OLD);
    assert!(!yard.building().join("0").exists());
    Ok(())
}

#[test]
fn an_engine_that_did_not_settle_on_the_disk_takes_the_place_of_none() -> Tested {
    let yard = Yard::with("ok")?;
    let folder = yard.old_engine()?;
    let said = yard.refusal_where(Step::Settle)?;
    let drafted = yard.building().join("0").join(ENGINE_FILE);
    assert!(said.contains(&drafted.display().to_string()), "{said}");
    assert_eq!((fs::read(folder.join(ENGINE_FILE))?, fs::read(folder.join(CONTEXT_FILE))?), (OLD.into(), OLD.into()));
    Ok(())
}

#[test]
fn a_stage_that_cannot_be_cleared_hides_no_reason_of_the_builder_and_fails_no_engine() -> Tested {
    let yard = Yard::with("fail")?;
    let wanted = format!("the builder `{}` failed with exit code 7", yard.builder.display());
    assert_eq!(yard.refusal_where(Step::Erase)?, wanted);
    change_mode(yard.tools.path(), "ok")?;
    let built = yard.built_where(Step::Erase)?;
    assert_eq!(fs::read(built.engine)?, b"engine bytes");
    assert!(yard.building().join("0").exists() && yard.building().join("1").exists());
    sift_infer::pack::engine(&yard.package, &yard.builder)?;
    assert!(!yard.building().join("0").exists());
    Ok(())
}

#[test]
fn an_engine_built_beside_another_leaves_the_files_of_the_other_alone() -> Tested {
    let yard = Yard::with("ok")?;
    let _other = Lock::file(&yard.building().join("0.lock"))?;
    let held = yard.building().join("0").join(ENGINE_FILE);
    fs::create_dir_all(yard.building().join("0"))?;
    fs::write(&held, OLD)?;
    let built = sift_infer::pack::engine(&yard.package, &yard.builder)?;
    assert_eq!(fs::read(built.engine)?, b"engine bytes");
    assert_eq!(fs::read(&held)?, OLD);
    Ok(())
}

#[test]
fn a_failed_builder_is_quoted_with_its_last_lines() -> Tested {
    let yard = Yard::with("explained")?;
    let failed = format!("the builder `{}` failed with exit code 7: ", yard.builder.display());
    let lines = "[E] reason 1; [E] reason 2; [E] reason 3; [E] reason 4; [E] reason 5";
    assert_eq!(yard.refusal()?, format!("{failed}{lines}"));
    change_mode(yard.tools.path(), "wordy")?;
    assert_eq!(yard.refusal()?, format!("{failed}{}ü", "x".repeat(1023)));
    Ok(())
}

#[test]
fn an_engine_file_without_a_byte_is_no_engine() -> Tested {
    let yard = Yard::with("empty-engine")?;
    let said = yard.refusal()?;
    assert!(said.starts_with("the builder wrote no engine file at "), "{said}");
    assert!(!yard.building().join("0").exists());
    Ok(())
}

#[test]
fn a_builder_that_says_too_much_is_told_as_that() -> Tested {
    let yard = Yard::with("endless")?;
    let program = yard.builder.display().to_string();
    let wanted = format!("the builder `{program}` said more than 16777216 bytes: it was ended");
    assert_eq!(yard.refusal()?, wanted);
    Ok(())
}

#[test]
fn a_gpu_whose_name_holds_no_letter_gets_a_folder_all_the_same() -> Tested {
    let yard = Yard::with("nameless")?;
    let built = sift_infer::pack::engine(&yard.package, &yard.builder)?;
    let expected = yard.package.join("engines").join("gpu-10.16.1").join(whole_box(&yard.cache.package));
    assert_eq!(built.folder, expected);
    Ok(())
}
