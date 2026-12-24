use sift_model::package::{Device as PackageDevice, Package};

use crate::profile::{Compiler, profile};
use crate::session::scanning::kernels_folder;
use crate::session::{Breakdown, CPU_PLAN, Runtime, Session, Shaping, built, session_builder};

pub(crate) fn bare(runtime: &Runtime, package: &Package, device: PackageDevice) -> Result<Session, Breakdown> {
    let profile = profile(package.formula(), Compiler::Rtx);
    let kernels = kernels_folder(package);
    let shaping = Shaping { threads: runtime.threads, record: None, kernels: &kernels, profile };
    let builder = session_builder(runtime, CPU_PLAN, shaping)?;
    let graph = package.files(device).graph;
    built(package, CPU_PLAN, builder, &graph)
}
