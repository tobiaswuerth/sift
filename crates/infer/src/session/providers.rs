use std::path::Path;

use sift_model::libraries::ModelRoute;

use crate::session::Breakdown;

pub(super) const RTX_PLUGIN: &str = if cfg!(windows) {
    "onnxruntime_providers_nv_tensorrt_rtx.dll"
} else {
    "libonnxruntime_providers_nv_tensorrt_rtx.so"
};
const TENSORRT_PROVIDER: &str =
    if cfg!(windows) { "onnxruntime_providers_tensorrt.dll" } else { "libonnxruntime_providers_tensorrt.so" };
const NOT_THERE: &str = "it is not there: `sift setup` brings the libraries of a route";

pub fn check_provider(route: ModelRoute, folder: &Path) -> Result<(), Breakdown> {
    let provider = match route {
        ModelRoute::TensorRt => TENSORRT_PROVIDER,
        ModelRoute::Rtx => RTX_PLUGIN,
        ModelRoute::Cpu => return Ok(()),
    };
    let path = folder.join(provider);
    if path.is_file() { Ok(()) } else { Err(Breakdown::Library { path, cause: NOT_THERE.to_owned() }) }
}
