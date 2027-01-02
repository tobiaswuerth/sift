use std::path::{Path, PathBuf};

use crate::libraries::{Libraries, ModelRoute, System, folder};
use crate::linux_libraries::{LINUX_RUNTIME_WHEEL, RTX_ON_LINUX, TENSORRT_ON_LINUX};
use crate::windows_libraries::{RTX_ON_WINDOWS, TENSORRT_ON_WINDOWS, WINDOWS_RUNTIME_WHEEL};

pub const CPU_SPEED: u64 = 1_119;
pub const TENSORRT_SPEED: u64 = 454_000;
pub const RTX_SPEED: u64 = 430_000;
const TENSORRT_MEMORY: u64 = 15_400_000_000;
const RTX_MEMORY: u64 = 3_340_000_000;
const TENSORRT_GENERATIONS: &[&str] = &["sm75", "sm86", "sm89", "sm120"];
const RTX_GENERATIONS: &[&str] = &["sm86", "sm89", "sm120", "sm121"];
const TENSORRT_DRIVER: &str = "580";
const TENSORRT_WAITS: Option<&str> = Some(
    "ONNX Runtime 1.32.0 does not run it whole, and sift offers it with the first release of ONNX Runtime that does",
);

const TENSORRT: Libraries = Libraries {
    route: ModelRoute::TensorRt,
    system: System::Linux,
    speed: TENSORRT_SPEED,
    memory: TENSORRT_MEMORY,
    least_driver: TENSORRT_DRIVER,
    generations: TENSORRT_GENERATIONS,
    hosted: true,
    waits: TENSORRT_WAITS,
    wheels: TENSORRT_ON_LINUX,
};

const RTX: Libraries = Libraries {
    route: ModelRoute::Rtx,
    system: System::Linux,
    speed: RTX_SPEED,
    memory: RTX_MEMORY,
    least_driver: "590.48.01",
    generations: RTX_GENERATIONS,
    hosted: false,
    waits: None,
    wheels: RTX_ON_LINUX,
};

const PROCESSOR: Libraries = Libraries {
    route: ModelRoute::Cpu,
    system: System::Linux,
    speed: CPU_SPEED,
    memory: 0,
    least_driver: "",
    generations: &[""],
    hosted: true,
    waits: None,
    wheels: &[LINUX_RUNTIME_WHEEL],
};

pub const LIBRARIES: &[Libraries] = &[
    Libraries { system: System::Windows, wheels: TENSORRT_ON_WINDOWS, ..TENSORRT },
    Libraries { system: System::Windows, least_driver: "580.88", wheels: RTX_ON_WINDOWS, ..RTX },
    Libraries { system: System::Windows, wheels: &[WINDOWS_RUNTIME_WHEEL], ..PROCESSOR },
    TENSORRT,
    RTX,
    PROCESSOR,
];

pub const HERE: System = if cfg!(windows) { System::Windows } else { System::Linux };

#[must_use]
pub fn supplied(route: ModelRoute) -> Option<&'static Libraries> {
    LIBRARIES.iter().find(|libraries| libraries.route == route && libraries.system == HERE)
}

#[must_use]
pub fn folders(route: ModelRoute) -> Vec<String> {
    let kinds = supplied(route).map_or_default(Libraries::kinds);
    kinds.iter().map(|needed| folder(route, needed)).collect()
}

const RUNTIME_LIBRARY: &str = if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so.1.32.0" };

#[must_use]
pub fn runtime_library(
    libraries: Option<&Path>,
    runtime: Option<&Path>,
    program: &Path,
    lies: impl Fn(&Path) -> bool,
) -> PathBuf {
    let brought = libraries.map(|folder| folder.join(RUNTIME_LIBRARY)).filter(|library| lies(library));
    brought.unwrap_or_else(|| providers_folder(None, runtime, program).join(RUNTIME_LIBRARY))
}

#[must_use]
pub fn providers_folder<'a>(libraries: Option<&'a Path>, runtime: Option<&'a Path>, program: &'a Path) -> &'a Path {
    libraries.or(runtime).or_else(|| program.parent()).unwrap_or_else(|| Path::new("."))
}
