use sift_model::package::{Device as PackageDevice, Package};
use sift_model::profile::{Compiler, profile};

use crate::session::opening::PartSession;
use crate::session::{Breakdown, CPU_PLAN, Runtime, Session, Shaping, exact, largest, session_builder};

pub(crate) fn bare(runtime: &Runtime, package: &Package, device: PackageDevice) -> Result<Session, Breakdown> {
    let formula = package.formula();
    let shaping =
        Shaping { record: None, kernels: None, profile: profile(formula.kind, largest(formula), Compiler::Rtx) };
    let builder = session_builder(runtime, CPU_PLAN, shaping)?;
    let inner = PartSession::open(runtime, builder, &package.files(device).graph)?;
    let bounds = exact(formula, formula.most_rows());
    Ok(Session { inner, route: CPU_PLAN.route, output: formula.output.clone(), bounds })
}
