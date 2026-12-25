use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sift_model::engines::PACKAGE_ENGINES;
use sift_model::package::{Device as PackageDevice, Package};

use crate::session::{Breakdown, RTX_FOLDER};

pub(super) const ENGINES: &str = PACKAGE_ENGINES;
const OTHER_FOLDERS: [&str; 2] = [RTX_FOLDER, ".building"];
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
            let others = depth == 0 && OTHER_FOLDERS.iter().any(|other| entry.file_name() == *other);
            if depth < MOST_ENGINE_DEPTH && !others {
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
