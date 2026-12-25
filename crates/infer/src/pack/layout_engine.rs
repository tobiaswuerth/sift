use std::ffi::OsString;

use sift_core::time::{Clock, Deadline};
use sift_model::layout_package::LayoutPackage;
use sift_model::package::{Device as PackageDevice, Trust};
use sift_model::rung::{ENGINE_RECORD, Rung};
use sift_store::files::Files;

use crate::pack::engine::{
    BUILDER_LEVEL, BUILDING_FOLDER, BuilderRun, BuiltEngine, ENGINE_CONTEXT_FILE, ENGINE_FILE, ENGINES_FOLDER,
    EngineWanted, PartAsked, build_part, folder_name,
};
use crate::pack::layout::{LayoutSizes, layout_signals};
use crate::pack::place::PackingPlace;
use crate::pack::{BuilderFault, PackFault};
use crate::session::outlining::{LAYOUT_PAGES, LAYOUT_PART, OUTLINE_COLOURS, PIXELS_INPUT};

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
        let made = temporary.join(LAYOUT_PART);
        let listed = [
            format!("--onnx={}", graph.display()),
            String::from("--stronglyTyped"),
            format!("--builderOptimizationLevel={BUILDER_LEVEL}"),
            format!("--minShapes={}", shaped(1, recipe.side)),
            format!("--optShapes={}", shaped(LAYOUT_USUAL_PAGES, recipe.side)),
            format!("--maxShapes={}", shaped(LAYOUT_PAGES, recipe.side)),
            format!("--saveEngine={}", made.join(ENGINE_FILE).display()),
            String::from("--skipInference"),
        ];
        let arguments: Vec<OsString> = listed.into_iter().map(OsString::from).collect();
        let asked = PartAsked { name: LAYOUT_PART, graph: &graph, signals: layout_signals(&sizes), arguments };
        let report = build_part(files, &run, temporary, asked)?;
        let folder = engines.join(folder_name(&report.device, &report.version)).join(rung.folder());
        let held = folder.join(LAYOUT_PART);
        for file in [ENGINE_FILE, ENGINE_CONTEXT_FILE] {
            files.rename(&made.join(file), &held.join(file))?;
        }
        let noted = temporary.join(ENGINE_RECORD);
        files.write(&noted, rung.written().as_bytes())?;
        files.rename(&noted, &folder.join(ENGINE_RECORD))?;
        let (engine, context) = (held.join(ENGINE_FILE), held.join(ENGINE_CONTEXT_FILE));
        Ok(BuiltEngine { folder, engine, context, device: report.device, version: report.version })
    })
}
