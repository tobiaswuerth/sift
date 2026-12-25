use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_engine::fault::Fault;
use sift_model::gpu::Gpu;
pub use sift_start::Prober;
use sift_start::{Consulted, Consulting, consult};

const QUERY: [&str; 2] = ["--query-gpu=name,driver_version,memory.total,compute_cap", "--format=csv,noheader,nounits"];
const PROBING: Duration = Duration::from_secs(10);
const MOST_SAID: usize = 64 << 10;
const MOST_QUOTED: usize = 200;

#[must_use]
pub fn probers() -> Vec<Prober> {
    let named = std::env::var_os("SystemRoot").map(PathBuf::from).filter(|system| system.is_absolute());
    sift_start::probers(named.or_else(|| Some(PathBuf::from("C:\\Windows"))))
}

fn absent(why: &str) -> Fault {
    Fault::Failed(format!("no NVIDIA GPU answers here: {why}"))
}

fn heard(prober: &Prober, clock: &dyn Clock) -> Result<Gpu, Fault> {
    let name = prober.program.display();
    let consulting = Consulting { clock, deadline: Deadline::within(clock, PROBING), most: MOST_SAID };
    let said = consult(&prober.program, &QUERY.map(OsString::from), &consulting);
    let Consulted { code, output } = said.map_err(|fault| absent(&format!("{name}: {fault}")))?;
    let text = String::from_utf8_lossy(&output);
    if code != Some(0) {
        let first = text.lines().next().unwrap_or_default();
        let first: String = first.chars().filter(|letter| !letter.is_control()).take(MOST_QUOTED).collect();
        return Err(absent(&format!("{name} ended with a failure: {first}")));
    }
    let listed = text.lines().find_map(Gpu::listed).map(|gpu| Gpu { hosted: prober.hosted, ..gpu });
    listed.ok_or_else(|| absent(&format!("{name} lists none")))
}

pub fn probed(probers: &[Prober], clock: &dyn Clock) -> Result<Gpu, Fault> {
    let (there, gone): (Vec<&Prober>, Vec<&Prober>) = probers.iter().partition(|prober| prober.program.is_file());
    let mut why = None;
    for prober in there.into_iter().chain(gone) {
        match heard(prober, clock) {
            Ok(gpu) => return Ok(gpu),
            Err(fault) => why = why.or(Some(fault)),
        }
    }
    Err(why.unwrap_or_else(|| absent("this system has no program to ask for one")))
}
