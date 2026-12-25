use std::ffi::OsString;
use std::path::Path;

use sift_core::time::{Clock, Deadline};
use sift_model::lines_package::LinesPackage;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::package::Trust;
use sift_store::files::Files;

use crate::line_reader::{DETECTOR_PART, LINE_RUNG, RECOGNISER_PART};
use crate::lines::sheet::{LONGEST_SHEET_SIDE, SHEET_LONG, SHEET_SHORT};
use crate::lines::strips::STRIP_HEIGHT;
use crate::pack::engine::{
    BUILDER_LEVEL, BUILDING_FOLDER, BuilderRun, BuiltEngine, ENGINE_FILE, ENGINES_FOLDER, EngineWanted, PartAsked,
    RungMade, build_part, settle,
};
use crate::pack::place::PackingPlace;
use crate::pack::reading::GraphSignals;
use crate::pack::{BuilderFault, PackFault};
use crate::session::lining::{LETTERS_OUTPUT, PICTURE_INPUT, REACH_OUTPUT, SPOTS_OUTPUT, WIDTHS_INPUT};

const CORNERS_OUTPUT: &str = "reg";
const LENGTHS_OUTPUT: &str = "ln";
const INK_OUTPUT: &str = "ink";
const TRAITS_OUTPUT: &str = "emb";
const LEAST_SHEET_SIDE: usize = 32;
const NARROWEST_STRIP: usize = 4;
const USUAL_STRIPS: u32 = 16;
const USUAL_STRIP_WIDTH: usize = 512;

fn sized(name: &str, element: Element, sides: &[&str]) -> ValueInfo {
    let side = |side: &&str| side.parse().map_or_else(|_| Dimension::Named((*side).to_owned()), Dimension::Fixed);
    ValueInfo { name: name.to_owned(), element, shape: sides.iter().map(side).collect() }
}

fn detector_signals() -> GraphSignals {
    let map = |name: &str| sized(name, Element::Float, &["pages", "kinds", "rows", "columns"]);
    GraphSignals {
        inputs: vec![sized(PICTURE_INPUT, Element::Float, &["pages", "1", "height", "width"])],
        outputs: vec![map(SPOTS_OUTPUT), map(REACH_OUTPUT), map(CORNERS_OUTPUT)],
    }
}

fn recogniser_signals() -> GraphSignals {
    let strip = STRIP_HEIGHT.to_string();
    GraphSignals {
        inputs: vec![
            sized(PICTURE_INPUT, Element::Float, &["strips", "1", &strip, "width"]),
            sized(WIDTHS_INPUT, Element::Int64, &["strips"]),
        ],
        outputs: vec![
            sized(LETTERS_OUTPUT, Element::Float, &["strips", "frames", "classes"]),
            sized(LENGTHS_OUTPUT, Element::Int64, &["strips"]),
            sized(INK_OUTPUT, Element::Float, &["strips", "tones"]),
            sized(TRAITS_OUTPUT, Element::Float, &["strips", "traits"]),
        ],
    }
}

fn sheets(height: usize, width: usize) -> String {
    format!("{PICTURE_INPUT}:1x1x{height}x{width}")
}

fn strips(rows: u32, width: usize) -> String {
    format!("{PICTURE_INPUT}:{rows}x1x{STRIP_HEIGHT}x{width},{WIDTHS_INPUT}:{rows}")
}

struct LinePart<'a> {
    name: &'static str,
    graph: &'a Path,
    signals: GraphSignals,
    shapes: [String; 3],
}

impl<'a> LinePart<'a> {
    fn asked(self, temporary: &Path) -> PartAsked<'a> {
        let [least, usual, most] = self.shapes;
        let listed = [
            format!("--onnx={}", self.graph.display()),
            String::from("--stronglyTyped"),
            format!("--builderOptimizationLevel={BUILDER_LEVEL}"),
            format!("--minShapes={least}"),
            format!("--optShapes={usual}"),
            format!("--maxShapes={most}"),
            format!("--saveEngine={}", temporary.join(self.name).join(ENGINE_FILE).display()),
            String::from("--skipInference"),
        ];
        let arguments: Vec<OsString> = listed.into_iter().map(OsString::from).collect();
        PartAsked { name: self.name, graph: self.graph, signals: self.signals, arguments }
    }
}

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
    let (pieces, widest) = (package.pieces(), usize::try_from(LINE_RUNG.tokens).unwrap_or(usize::MAX));
    let engines = wanted.package.join(ENGINES_FOLDER);
    let place = PackingPlace::begin(files, &engines.join(BUILDING_FOLDER))?;
    place.run(|temporary| {
        let run = BuilderRun { clock, deadline, builder: wanted.builder };
        let detector = LinePart {
            name: DETECTOR_PART,
            graph: &pieces.detector,
            signals: detector_signals(),
            shapes: [
                sheets(LEAST_SHEET_SIDE, LEAST_SHEET_SIDE),
                sheets(SHEET_LONG, SHEET_SHORT),
                sheets(LONGEST_SHEET_SIDE, LONGEST_SHEET_SIDE),
            ],
        };
        let recogniser = LinePart {
            name: RECOGNISER_PART,
            graph: &pieces.recogniser,
            signals: recogniser_signals(),
            shapes: [
                strips(1, NARROWEST_STRIP),
                strips(USUAL_STRIPS, USUAL_STRIP_WIDTH),
                strips(LINE_RUNG.rows, widest),
            ],
        };
        build_part(files, &run, temporary, detector.asked(temporary))?;
        let report = build_part(files, &run, temporary, recogniser.asked(temporary))?;
        let parts = [DETECTOR_PART, RECOGNISER_PART];
        let made = RungMade { engines: &engines, temporary, parts: &parts, shown: RECOGNISER_PART, rung: LINE_RUNG };
        settle(files, report, &made)
    })
}
