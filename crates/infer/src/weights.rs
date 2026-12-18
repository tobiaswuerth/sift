use std::collections::HashMap;

use candle_core::{DType, Device, Error, Result, Tensor};

pub(crate) struct Weights {
    held: HashMap<String, Tensor>,
    prefix: &'static str,
    kind: DType,
    device: Device,
}

impl Weights {
    /// The weights as stored; a body kept under `model.`, beside a head of its own, is found there.
    pub(crate) fn new(held: HashMap<String, Tensor>, kind: DType, device: Device) -> Self {
        let prefix = if held.keys().any(|name| name.starts_with("model.")) { "model." } else { "" };
        Self { held, prefix, kind, device }
    }

    pub(crate) fn plain(&mut self, name: &str) -> Result<Tensor> {
        let found = self.held.remove(name);
        let found = found.ok_or_else(|| Error::Msg(format!("the weights lack the tensor `{name}`")))?;
        found.to_dtype(self.kind)?.to_device(&self.device)
    }

    pub(crate) fn body(&mut self, name: &str) -> Result<Tensor> {
        self.plain(&format!("{}{name}", self.prefix))
    }

    pub(crate) fn turned(&mut self, name: &str) -> Result<Tensor> {
        self.body(name)?.t()?.contiguous()
    }

    pub(crate) fn spare(&mut self, name: &str) -> Result<Option<Tensor>> {
        if self.held.contains_key(name) { self.plain(name).map(Some) } else { Ok(None) }
    }
}
