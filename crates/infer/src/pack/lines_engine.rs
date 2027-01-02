use sift_core::time::{Clock, Deadline};
use sift_model::lines_package::LinesPackage;
use sift_model::package::Trust;
use sift_store::files::Files;

use crate::pack::engine::{
    BUILDING_FOLDER, BuilderRun, BuiltEngine, ENGINES_FOLDER, EngineWanted, PartAsked, RungMade, build_part, settle,
};
use crate::pack::place::PackingPlace;
use crate::pack::{BuilderFault, PackFault};
use crate::part_shapes::{sheet_range, strip_range};
use crate::reader_engines::LINE_RUNG;
use crate::session::lining::{DETECTOR_PART, RECOGNISER_PART};
use crate::signals::{detector_signals, recogniser_signals};

pub(crate) fn build_lines(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    wanted: &EngineWanted<'_>,
) -> Result<BuiltEngine, PackFault> {
    let package = LinesPackage::open(files, wanted.package, Trust::Contents, deadline)?;
    if wanted.rows.is_some_and(|rows| rows != LINE_RUNG.rows) {
        let asked = wanted.rows.unwrap_or(0);
        return Err(BuilderFault::Rungless { asked, offered: LINE_RUNG.rows.to_string() }.into());
    }
    let pieces = package.pieces();
    let engines = wanted.package.join(ENGINES_FOLDER);
    let place = PackingPlace::begin(files, &engines.join(BUILDING_FOLDER))?;
    place.run(|temporary| {
        let run = BuilderRun { clock, deadline, builder: wanted.builder };
        let sheets = PartAsked {
            name: DETECTOR_PART,
            graph: &pieces.detector,
            signals: detector_signals(),
            range: sheet_range(),
        };
        let strips = PartAsked {
            name: RECOGNISER_PART,
            graph: &pieces.recogniser,
            signals: recogniser_signals(),
            range: strip_range(),
        };
        build_part(files, &run, temporary, sheets)?;
        let report = build_part(files, &run, temporary, strips)?;
        let parts = [DETECTOR_PART, RECOGNISER_PART];
        let made = RungMade { engines: &engines, temporary, parts: &parts, shown: RECOGNISER_PART, rung: LINE_RUNG };
        settle(files, report, &made)
    })
}
