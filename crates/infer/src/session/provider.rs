use std::path::Path;

use ort::environment::Environment;
use ort::session::builder::SessionBuilder;
use sift_model::libraries::RTX_PROVIDER_FILE;
pub use sift_model::prepared_shapes::{GraphTaken, ShapeRange};

use crate::session::plugged::Plugged;
use crate::session::{Breakdown, fault};

const RTX_PROVIDER: &str = "NvTensorRTRTXExecutionProvider";
const CACHE_OPTION: &str = "nv_runtime_cache_path";
const PROFILE_MIN: &str = "nv_profile_min_shapes";
const PROFILE_OPT: &str = "nv_profile_opt_shapes";
const PROFILE_MAX: &str = "nv_profile_max_shapes";
const LEFT_OPERATORS: &str = "nv_op_types_to_exclude";
const CONTEXT_ENABLE: &str = "ep.context_enable";
const CONTEXT_PATH: &str = "ep.context_file_path";
const CONTEXT_EMBED: &str = "ep.context_embed_mode";
const CONTEXT_ON: &str = "1";
const CONTEXT_EXTERNAL: &str = "0";

pub struct GraphAsked<'a> {
    pub environment: &'a Environment,
    pub providers: &'a Path,
    pub kernels: &'a Path,
    pub taken: &'a GraphTaken,
}

pub trait GraphProvider: Send + Sync {
    fn attached(&self, builder: SessionBuilder, asked: &GraphAsked<'_>) -> Result<SessionBuilder, Breakdown>;
}

#[derive(Default)]
pub struct RtxProvider {
    plugged: Plugged,
}

impl GraphProvider for RtxProvider {
    fn attached(&self, builder: SessionBuilder, asked: &GraphAsked<'_>) -> Result<SessionBuilder, Breakdown> {
        let GraphAsked { environment, providers, kernels, taken } = *asked;
        let plugin = providers.join(RTX_PROVIDER_FILE);
        let kernels = kernels.display().to_string();
        let mut told = vec![[CACHE_OPTION, kernels.as_str()]];
        let builder = match taken {
            GraphTaken::Between(ShapeRange { least, usual, most }) => {
                told.extend([[PROFILE_MIN, least], [PROFILE_OPT, usual], [PROFILE_MAX, most]]);
                builder
            }
            GraphTaken::Singly { side, left } => {
                told.push([LEFT_OPERATORS, left]);
                builder.with_dimension_override(side, 1).map_err(fault)?
            }
        };
        let options: Vec<_> =
            told.iter().map(|[option, value]| (format!("{RTX_PROVIDER}.{option}"), (*value).to_owned())).collect();
        let registered = self.plugged.once(|| environment.register_ep_library(RTX_PROVIDER, plugin).map_err(fault));
        let devices: Vec<_> =
            environment.devices().filter(|device| matches!(device.ep(), Ok(name) if name == RTX_PROVIDER)).collect();
        let absent =
            devices.is_empty().then_some(Breakdown::Runtime(format!("the provider {RTX_PROVIDER} offers no device")));
        let attached = builder.with_devices(devices, Some(options.as_slice())).map_err(fault);
        let ready = absent.map_or(attached, Err::<SessionBuilder, Breakdown>);
        registered.and(ready)
    }
}

pub(super) fn recording(builder: SessionBuilder, context: &Path) -> Result<SessionBuilder, Breakdown> {
    let builder = builder.with_config_entry(CONTEXT_ENABLE, CONTEXT_ON).map_err(fault)?;
    let builder = builder.with_config_entry(CONTEXT_PATH, context.to_string_lossy()).map_err(fault)?;
    builder.with_config_entry(CONTEXT_EMBED, CONTEXT_EXTERNAL).map_err(fault)
}
