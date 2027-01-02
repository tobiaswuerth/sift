use sift_core::time::{Clock, Deadline};
use sift_model::layout_package::LayoutPackage;
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::rung::Rung;
use sift_store::files::Files;

use crate::pack::engine::{
    BUILDING_FOLDER, BuilderRun, BuiltEngine, ENGINES_FOLDER, EngineWanted, PartAsked, RungMade, build_part, settle,
};
use crate::pack::layout::{LayoutSizes, layout_signals};
use crate::pack::place::PackingPlace;
use crate::pack::{BuilderFault, PackFault};
use crate::session::outlining::{LAYOUT_PAGES, LAYOUT_PART, OUTLINE_COLOURS, PIXELS_INPUT};
use crate::session::provider::ShapeRange;

const LAYOUT_USUAL_PAGES: u32 = 4;

fn shaped(pages: u32, side: u32) -> String {
    format!("{PIXELS_INPUT}:{pages}x{OUTLINE_COLOURS}x{side}x{side}")
}

pub(crate) fn build_layout(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    wanted: &EngineWanted<'_>,
) -> Result<BuiltEngine, PackFault> {
    let package = LayoutPackage::open(files, wanted.package, Trust::Contents, deadline)?;
    if wanted.rows.is_some_and(|rows| rows != LAYOUT_PAGES) {
        let asked = wanted.rows.unwrap_or(0);
        return Err(BuilderFault::Rungless { asked, offered: LAYOUT_PAGES.to_string() }.into());
    }
    let recipe = package.recipe();
    let far = |size: u32| usize::try_from(size).unwrap_or(usize::MAX);
    let sizes = LayoutSizes { side: far(recipe.side), queries: far(recipe.queries), kinds: recipe.labels.len() };
    let rung = Rung { rows: LAYOUT_PAGES, tokens: recipe.side };
    let engines = wanted.package.join(ENGINES_FOLDER);
    let place = PackingPlace::begin(files, &engines.join(BUILDING_FOLDER))?;
    place.run(|temporary| {
        let run = BuilderRun { clock, deadline, builder: wanted.builder };
        let graph = package.files(PackageDevice::Gpu).graph;
        let [least, usual, most] = [1, LAYOUT_USUAL_PAGES, LAYOUT_PAGES].map(|pages| shaped(pages, recipe.side));
        let (signals, range) = (layout_signals(&sizes), ShapeRange { least, usual, most });
        let asked = PartAsked { name: LAYOUT_PART, graph: &graph, signals, range };
        let report = build_part(files, &run, temporary, asked)?;
        let parts = [LAYOUT_PART];
        settle(files, report, &RungMade { engines: &engines, temporary, parts: &parts, shown: LAYOUT_PART, rung })
    })
}
