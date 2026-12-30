use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::outlines::PageOutliner;
use sift_infer::session::outlining::Outlines;
use sift_model::layout_package::{LayoutPackage, LayoutReference};
use sift_model::package::{Device, Trust};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::laid::{LaidOut, laid_out};
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_layout::{
    CellScores, PLAN_BOX_NUMBERS, PLAN_CLASSES, PLAN_QUERIES, PLAN_SIDE, TinyLayout, published_layout,
};

use crate::Tested;
use crate::rig::runtime_folder;

const GRAPH_SLACK: f32 = 1.0e-4;
const LARGE_SIDE: usize = 2_048;
const SAME_ON_EVERY_PLATFORM: &str = "a1a3fba45a2d39a3b462c9c22f361901f7c43e6cb8375e8e76a4afc42c4f36d5";
const HALF_SLACK: f32 = 1.0e-2;
const WIDE_SIDE: usize = 416;
const WARP_VALUES: usize = 5;

pub(crate) struct LayoutBench {
    pub(crate) model: TinyLayout,
    pub(crate) package: LayoutPackage,
    _kept: tempfile::TempDir,
}

fn opened_layout(folder: &Path) -> Result<LayoutPackage, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    Ok(LayoutPackage::open(&Disk::from(Arc::clone(&clock)), folder, Trust::Contents, deadline)?)
}

impl LayoutBench {
    pub(crate) fn folder(&self) -> std::path::PathBuf {
        self.package.files(Device::Cpu).graph.ancestors().nth(2).map_or_else(std::path::PathBuf::new, Path::to_path_buf)
    }
}

pub(crate) fn layout_bench(side: usize, scores: CellScores) -> Result<LayoutBench, Box<dyn std::error::Error>> {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    let model = published_layout(&source, side, scores)?;
    let packed = sift_infer::pack::pack(&source, &kept.path().join("packed"), 0, sift_testkit::runtime::shared()?)?;
    Ok(LayoutBench { model, package: opened_layout(&packed.path)?, _kept: kept })
}

fn page(seed: u64, side: usize) -> Vec<f32> {
    let mut seeded = Seeded::new(seed);
    let count = side.saturating_mul(side).saturating_mul(3);
    (0..count).map(|_| f32::from(u8::try_from(seeded.below(256)).unwrap_or(0))).collect()
}

fn assert_near(name: &str, found: &[f32], wanted: &[f32], slack: f32) {
    assert_eq!(found.len(), wanted.len(), "{name}");
    let apart = found.iter().zip(wanted).map(|(one, other)| (one - other).abs()).fold(0.0_f32, f32::max);
    assert!(apart <= slack, "{name} is {apart} apart");
}

fn assert_page(outlines: &Outlines, number: usize, laid: &LaidOut, slack: f32) {
    let part = |all: &[f32], each: usize| all.chunks(each).nth(number).map_or_else(Vec::new, <[f32]>::to_vec);
    let square = PLAN_QUERIES.saturating_mul(PLAN_QUERIES);
    assert_near("logits", &part(&outlines.logits, PLAN_QUERIES.saturating_mul(PLAN_CLASSES)), &laid.logits, slack);
    assert_near("boxes", &part(&outlines.boxes, PLAN_QUERIES.saturating_mul(PLAN_BOX_NUMBERS)), &laid.boxes, slack);
    assert_near("relative", &part(&outlines.relative, square), &laid.relative, slack);
    assert_near("successor", &part(&outlines.successor, square), &laid.successor, slack);
    assert_near("warp", &part(&outlines.warp, WARP_VALUES), &laid.warp, slack);
}

#[test]
fn the_packed_layout_graph_finds_on_each_page_of_a_batch_what_plain_arithmetic_finds() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let pages = [page(5, PLAN_SIDE), page(6, PLAN_SIDE)];
    let mut outliner = PageOutliner::of(sift_testkit::runtime::shared()?, &bench.package, Device::Cpu)?;
    let seen = outliner.outline(&pages.concat())?;
    assert_eq!(seen.pages, 2);
    for (number, picture) in pages.iter().enumerate() {
        assert_page(&seen, number, &laid_out(&bench.model, picture), GRAPH_SLACK);
    }
    assert_eq!(outliner.outline(&[])?, Outlines::default());
    Ok(())
}

#[test]
fn the_half_graph_of_a_layout_model_finds_nearly_what_plain_arithmetic_finds() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let picture = page(5, PLAN_SIDE);
    let mut outliner = PageOutliner::of(sift_testkit::runtime::shared()?, &bench.package, Device::Gpu)?;
    let seen = outliner.outline(&picture)?;
    assert_page(&seen, 0, &laid_out(&bench.model, &picture), HALF_SLACK);
    Ok(())
}

#[test]
fn on_a_wide_page_a_cell_at_the_border_is_no_place_to_start_a_box_from() -> Tested {
    let bench = layout_bench(WIDE_SIDE, CellScores::Alike)?;
    let picture = page(7, WIDE_SIDE);
    let mut outliner = PageOutliner::of(sift_testkit::runtime::shared()?, &bench.package, Device::Cpu)?;
    let seen = outliner.outline(&picture)?;
    assert_page(&seen, 0, &laid_out(&bench.model, &picture), GRAPH_SLACK);
    let first: Vec<f32> = seen.boxes.iter().take(PLAN_BOX_NUMBERS).map(|share| (share * 100.0).round()).collect();
    assert_eq!(first, vec![100.0; PLAN_BOX_NUMBERS]);
    Ok(())
}

#[test]
fn a_packed_layout_model_states_its_shape_and_finds_its_reference_again() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let recipe = bench.package.recipe();
    assert_eq!((recipe.side, recipe.queries), (64, 6));
    assert_eq!(recipe.labels, ["kind0", "kind1", "kind2"]);
    let reference = bench.package.reference();
    assert_eq!(reference.found.len(), PLAN_QUERIES);
    let runtime = sift_testkit::runtime::shared()?;
    let mut outliner = PageOutliner::of(runtime, &bench.package, Device::Cpu)?.checked(reference)?;
    assert_eq!(outliner.reread()?.text(), reference.text());
    let half = bench.package.files(Device::Gpu);
    let single = bench.package.files(Device::Cpu);
    let sizes = [std::fs::metadata(&half.weights)?.len(), std::fs::metadata(&single.weights)?.len()];
    assert_eq!(sizes.map(|size| size > 0), [true, true]);
    assert_eq!(half.graph.file_name(), single.graph.file_name());
    Ok(())
}

#[test]
fn a_layout_model_that_finds_another_box_than_its_reference_is_refused_with_the_box() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let runtime = sift_testkit::runtime::shared()?;
    let reference = bench.package.reference();
    let refused = |other: LayoutReference| {
        let opened = PageOutliner::of(runtime, &bench.package, Device::Cpu);
        opened.and_then(|outliner| outliner.checked(&other)).err().map(|fault| fault.to_string())
    };
    assert_eq!(refused(reference.clone()), None);
    let mut renamed = reference.clone();
    if let Some(found) = renamed.found.get_mut(2) {
        found.kind = found.kind.wrapping_add(7);
    }
    let said = "the reference check failed at box 2 of what the layout model finds";
    assert_eq!(refused(renamed).as_deref(), Some(said));
    let mut moved = reference.clone();
    if let Some(found) = moved.found.first_mut() {
        found.bounds = found.bounds.map(|number| number + 0.5);
    }
    let first = "the reference check failed at box 0 of what the layout model finds";
    assert_eq!(refused(moved).as_deref(), Some(first));
    let mut unsure = reference.clone();
    if let Some(found) = unsure.found.get_mut(5) {
        found.sure = if found.sure > 0.5 { found.sure - 0.3 } else { found.sure + 0.3 };
    }
    let last = "the reference check failed at box 5 of what the layout model finds";
    assert_eq!(refused(unsure).as_deref(), Some(last));
    Ok(())
}

#[test]
fn the_pack_command_packs_a_layout_model_and_packing_it_again_gives_the_same_package() -> Tested {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    published_layout(&source, PLAN_SIDE, CellScores::Varied)?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("pack");
    let ran = command.arg("--from").arg(&source).arg("--to").arg(kept.path().join("packed")).output()?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let printed = String::from_utf8_lossy(&ran.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.get(1), Some(&"reference check: passed"));
    let written = PathBuf::from(lines.first().ok_or("the path line")?);
    let package = opened_layout(&written)?;
    let again = sift_infer::pack::pack(&source, &kept.path().join("other"), 0, sift_testkit::runtime::shared()?)?;
    assert_eq!(again.path.file_name(), written.file_name());
    assert_eq!(package.name().to_string().len(), 64);
    Ok(())
}

#[test]
fn a_layout_model_with_many_places_in_its_table_packs_to_the_same_package_on_every_platform() -> Tested {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    published_layout(&source, LARGE_SIDE, CellScores::Varied)?;
    let packed = sift_infer::pack::pack(&source, &kept.path().join("packed"), 0, sift_testkit::runtime::shared()?)?;
    let name = packed.path.file_name().map(|name| name.to_string_lossy().into_owned());
    assert_eq!(name.as_deref(), Some(SAME_ON_EVERY_PLATFORM));
    Ok(())
}

#[test]
fn the_engine_command_builds_a_layout_package_s_engine_for_one_to_eight_pages() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let folder = bench.folder();
    let tools = tempfile::tempdir()?;
    let builder = crate::engine::compile(tools.path(), "ok")?;
    let built = |rows: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
        command.arg("engine").arg("--package").arg(&folder).arg("--builder").arg(&builder);
        command.args(rows.map(|rows| ["--rows", rows]).into_iter().flatten()).output()
    };
    let ran = built(None)?;
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let rung = folder.join("engines").join("nvidia-geforce-rtx-4090-10.16.1").join("8x64");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), format!("{}\n", rung.display()));
    assert_eq!(std::fs::read_to_string(rung.join("engine.json"))?, "{\"rows\":8,\"tokens\":64}");
    let held = rung.join("layout");
    assert_eq!(std::fs::read(held.join("engine.plan"))?, b"engine bytes");
    let context = std::fs::read(held.join("context.onnx"))?;
    let text = String::from_utf8_lossy(&context);
    assert!(text.contains("EPContext") && text.contains("engine.plan") && text.contains("pixels"), "{text}");
    let calls = std::fs::read_to_string(tools.path().join("calls.txt"))?;
    let said = calls.replace(&folder.display().to_string(), "PACKAGE").replace('\\', "/");
    let shapes = "--minShapes=pixels:1x3x64x64\n--optShapes=pixels:4x3x64x64\n--maxShapes=pixels:8x3x64x64\n";
    assert!(
        said.contains("--onnx=PACKAGE/graphs.gpu/layout.onnx\n--stronglyTyped\n") && said.contains(shapes),
        "{said}"
    );
    assert_eq!(said.matches("--onnx=").count(), 1);
    let refused = built(Some("3"))?;
    let none = "sift-model: an engine of 3 rows is no size sift builds for this model: choose one of 8\n";
    assert_eq!((refused.status.code(), String::from_utf8_lossy(&refused.stderr).as_ref()), (Some(1), none));
    assert_eq!(built(Some("8"))?.status.code(), Some(0));
    Ok(())
}
