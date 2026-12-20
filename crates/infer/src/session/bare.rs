use sift_model::package::{Device as PackageDevice, Package};

use crate::session::{Breakdown, Course, ROUTE_PLANS, Runtime, Session, built, session_builder};

pub(crate) fn bare(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let plan = ROUTE_PLANS.iter().copied().find(|plan| plan.course == Course::Cpu);
    let Some(plan) = plan else {
        return Err(Breakdown::Runtime("the cpu route is absent".to_owned()));
    };
    let builder = session_builder(&runtime.environment, &runtime.library, plan, runtime.threads, None)?;
    let graph = package.files(PackageDevice::Cpu).graph;
    built(package, plan, builder, &graph)
}
