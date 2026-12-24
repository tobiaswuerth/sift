use sift_engine::fault::Fault;
use sift_model::gpu::{Gpu, gigabytes};
use sift_model::supplied::CPU_SPEED;

use crate::arguments::Hardware;
use crate::setup::console::Console;
use crate::setup::directions::Routes;
use crate::setup::dwelling::free;
use crate::setup::plan::Findings;

const WHAT_RUNS: &str = "What runs the models?";
const WHOLE_TIMES: u64 = 100;
const ON_GPU: &str = "1";
const ON_PROCESSOR: &str = "2";

fn times(fastest: u64) -> String {
    let tenths = fastest.saturating_mul(10).checked_div(CPU_SPEED).unwrap_or_default();
    if tenths >= WHOLE_TIMES { format!("{}", tenths / 10) } else { format!("{}.{}", tenths / 10, tenths % 10) }
}

fn offer(console: &mut Console<'_>, findings: &Findings<'_>, routes: &Routes<'_>) -> Result<(), Fault> {
    let described = |gpu: &Gpu| format!("the GPU {} with {}, driver {}", gpu.name, gigabytes(gpu.memory), gpu.driver);
    console.say(&format!("  This machine has {}.", routes.gpu.as_ref().map_or_default(described)))?;
    let (on_gpu, on_processor) = (findings.plan(Hardware::Gpu)?, findings.plan(Hardware::Cpu)?);
    let libraries = on_gpu.course.supplies.as_ref().map(|supplies| supplies.libraries);
    let taken = libraries.map_or_default(|libraries| format!(", {} of its memory", gigabytes(libraries.memory)));
    let slower = libraries.map_or_default(|libraries| format!("; about {} times slower", times(libraries.speed)));
    console.say(&format!("  {ON_GPU}  the GPU        {}{taken}", on_gpu.demand()))?;
    console.say(&format!("  {ON_PROCESSOR}  the processor  {}{slower}", on_processor.demand()))
}

pub(crate) fn device(console: &mut Console<'_>, findings: &Findings<'_>) -> Result<Hardware, Fault> {
    let routes = findings.directions.routes();
    let usual = findings.directions.usual();
    console.title(2, WHAT_RUNS)?;
    if routes.offered.is_empty() {
        let (hindrance, room) = (routes.hindrance(), findings.plan(usual)?.demand());
        let free = gigabytes(free(findings.packages.home)?);
        let taken = if usual == Hardware::Gpu {
            let invoked = console.invoked;
            format!("The GPU, as it is set: {hindrance}. `{invoked} setup --device cpu` takes the processor.")
        } else {
            format!("The processor: {hindrance}.")
        };
        console.say(&format!("  {taken}\n  {room}; {free} are free."))?;
        return Ok(usual);
    }
    offer(console, findings, routes)?;
    let proposed = if usual == Hardware::Gpu { ON_GPU } else { ON_PROCESSOR };
    loop {
        match console.ask("  Your choice", proposed)?.to_ascii_lowercase().as_str() {
            ON_GPU | "gpu" => return Ok(Hardware::Gpu),
            ON_PROCESSOR | "cpu" | "processor" => return Ok(Hardware::Cpu),
            other => console.say(&format!("  `{other}` is no choice: type {ON_GPU} or {ON_PROCESSOR}"))?,
        }
    }
}
