use std::path::{Path, PathBuf};

use sift_model::engines::PACKAGE_ENGINES;
use sift_model::package::{Device as PackageDevice, Package};

use crate::session::RTX_FOLDER;

pub(super) fn kernels_folder(package: &Package) -> PathBuf {
    let graph = package.files(PackageDevice::Cpu).graph;
    let relative = Path::new(&package.formula().files.cpu.graph);
    let depth = relative.components().count();
    let total = graph.components().count();
    let mut folder = graph.components().take(total.saturating_sub(depth)).collect::<PathBuf>();
    folder.push(PACKAGE_ENGINES);
    folder.join(RTX_FOLDER)
}
