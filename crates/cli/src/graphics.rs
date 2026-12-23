use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_engine::fault::Fault;
use sift_model::gpu::Gpu;
use sift_start::{Consulted, Consulting, consult};

const QUERY: [&str; 2] = ["--query-gpu=name,driver_version,memory.total,compute_cap", "--format=csv,noheader,nounits"];
const PROBING: Duration = Duration::from_secs(10);
const MOST_SAID: usize = 64 << 10;

pub struct Prober {
    pub program: PathBuf,
    pub hosted: bool,
}

#[cfg(windows)]
pub(crate) fn probers() -> Vec<Prober> {
    let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    vec![Prober { program: system.join("System32").join("nvidia-smi.exe"), hosted: false }]
}

#[cfg(not(windows))]
pub(crate) fn probers() -> Vec<Prober> {
    let hosted = Prober { program: PathBuf::from("/usr/lib/wsl/lib/nvidia-smi"), hosted: true };
    vec![hosted, Prober { program: PathBuf::from("/usr/bin/nvidia-smi"), hosted: false }]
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
    let listed = text.lines().find_map(Gpu::listed).filter(|_| code == Some(0));
    let gpu = listed.map(|gpu| Gpu { hosted: prober.hosted, ..gpu });
    gpu.ok_or_else(|| absent(&format!("{name} lists none")))
}

pub fn probed(probers: &[Prober], clock: &dyn Clock) -> Result<Gpu, Fault> {
    let mut found = Err(absent("this system has no program to ask for one"));
    for prober in probers {
        found = heard(prober, clock);
        if found.is_ok() {
            break;
        }
    }
    found
}
