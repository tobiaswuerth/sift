use sift_model::package::{Device as PackageDevice, Package};

use crate::session::{Breakdown, CPU_PLAN, Runtime, Session, Shaping, built, session_builder};

pub(crate) fn bare(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let shaping = Shaping {
        threads: runtime.threads,
        cache: None,
        most_tokens: package.formula().most_tokens,
        most_rows: package.formula().most_rows(),
    };
    let builder = session_builder(&runtime.environment, &runtime.library, CPU_PLAN, shaping)?;
    let graph = package.files(PackageDevice::Cpu).graph;
    built(package, CPU_PLAN, builder, &graph)
}
