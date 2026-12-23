use crate::libraries::{Libraries, ModelRoute, System, folder};
use crate::linux_libraries::{RTX_ON_LINUX, TENSORRT_ON_LINUX};
use crate::windows_libraries::{RTX_ON_WINDOWS, TENSORRT_ON_WINDOWS};

pub const CPU_SPEED: u64 = 1_119;
const TENSORRT_SPEED: u64 = 377_695;
const RTX_SPEED: u64 = 284_454;
const TENSORRT_MEMORY: u64 = 15_400_000_000;
const RTX_MEMORY: u64 = 2_100_000_000;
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

pub const LIBRARIES: &[Libraries] = &[
    Libraries { system: System::Windows, wheels: TENSORRT_ON_WINDOWS, ..TENSORRT },
    Libraries { system: System::Windows, least_driver: "580.88", wheels: RTX_ON_WINDOWS, ..RTX },
    TENSORRT,
    RTX,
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
