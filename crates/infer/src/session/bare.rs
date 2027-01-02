use sift_model::package::{Device as PackageDevice, Package};

use crate::profile::{Compiler, profile};
use crate::session::opening::PartSession;
use crate::session::{Breakdown, CPU_PLAN, Runtime, Session, Shaping, built, session_builder};

pub(crate) fn bare(runtime: &Runtime, package: &Package, device: PackageDevice) -> Result<Session, Breakdown> {
    let profile = profile(package.formula(), Compiler::Rtx);
    let shaping = Shaping { record: None, kernels: None, profile };
    let builder = session_builder(runtime, CPU_PLAN, shaping)?;
    let graph = package.files(device).graph;
    Ok(built(package, CPU_PLAN, PartSession::open(runtime, builder, &graph)?))
}
