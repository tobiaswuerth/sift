use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sift_model::package::{Device as PackageDevice, Package};

use crate::session::{Breakdown, RTX_FOLDER};

const ENGINES: &str = "engines";
const CONTEXT_SUFFIX: &str = "onnx";
const MOST_ENGINE_DEPTH: usize = 3;

pub(super) fn kernels_folder(package: &Package) -> PathBuf {
    engines_folder(package).join(RTX_FOLDER)
}

pub(super) fn engines_folder(package: &Package) -> PathBuf {
    let graph = package.files(PackageDevice::Cpu).graph;
    let relative = Path::new(&package.formula().files.cpu.graph);
    let depth = relative.components().count();
    let total = graph.components().count();
    let mut folder = graph.components().take(total.saturating_sub(depth)).collect::<PathBuf>();
    folder.push(ENGINES);
    folder
}

struct Context {
    path: PathBuf,
    modified: SystemTime,
}

pub(super) fn contexts(folder: &Path) -> Result<Vec<PathBuf>, Breakdown> {
    let mut found = Vec::new();
    gather(folder, 0, &mut found)?;
    found.sort_by(|left, right| right.modified.cmp(&left.modified).then(left.path.cmp(&right.path)));
    Ok(found.into_iter().map(|context| context.path).collect())
}

fn gather(folder: &Path, depth: usize, found: &mut Vec<Context>) -> Result<(), Breakdown> {
    let entries = match folder.read_dir() {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(unreadable(folder, &error)),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if depth < MOST_ENGINE_DEPTH {
                gather(&path, depth.saturating_add(1), found)?;
            }
            continue;
        }
        if path.extension().is_some_and(|extension| extension.to_str() == Some(CONTEXT_SUFFIX)) {
            let modified = entry.metadata()?.modified()?;
            found.push(Context { path, modified });
        }
    }
    Ok(())
}

fn unreadable(path: &Path, error: &io::Error) -> Breakdown {
    Breakdown::Runtime(format!("the folder {} cannot be read: {error}", path.display()))
}
