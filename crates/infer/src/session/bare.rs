use sift_model::package::{Device as PackageDevice, Package};

use crate::session::{Breakdown, CPU_PLAN, Runtime, Session, built, session_builder};

pub(crate) fn bare(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let builder = session_builder(&runtime.environment, &runtime.library, CPU_PLAN, runtime.threads, None)?;
    let graph = package.files(PackageDevice::Cpu).graph;
    built(package, CPU_PLAN, builder, &graph)
}
