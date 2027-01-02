use sift_core::hash::Hashing;

use crate::gpu::{Gpu, Misfit};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelRoute {
    TensorRt,
    Rtx,
    #[default]
    Cpu,
}

const FASTEST_FIRST: [ModelRoute; 3] = [ModelRoute::TensorRt, ModelRoute::Rtx, ModelRoute::Cpu];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Windows,
    Linux,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packing {
    Stored,
    Deflated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Library {
    pub name: &'static str,
    pub first: u64,
    pub packed: u64,
    pub packing: Packing,
    pub length: u64,
    pub digest: &'static str,
    pub generation: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wheel {
    pub address: &'static str,
    pub length: u64,
    pub libraries: &'static [Library],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Libraries {
    pub route: ModelRoute,
    pub system: System,
    pub speed: u64,
    pub memory: u64,
    pub least_driver: &'static str,
    pub generations: &'static [&'static str],
    pub hosted: bool,
    pub waits: Option<&'static str>,
    pub wheels: &'static [Wheel],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Needed {
    pub address: &'static str,
    pub whole: u64,
    pub library: Library,
}

pub const RTX_PROVIDER_FILE: &str = if cfg!(windows) {
    "onnxruntime_providers_nv_tensorrt_rtx.dll"
} else {
    "libonnxruntime_providers_nv_tensorrt_rtx.so"
};
pub const TENSORRT_PROVIDER_FILE: &str =
    if cfg!(windows) { "onnxruntime_providers_tensorrt.dll" } else { "libonnxruntime_providers_tensorrt.so" };

impl ModelRoute {
    #[must_use]
    pub const fn provider(self) -> Option<&'static str> {
        match self {
            Self::TensorRt => Some(TENSORRT_PROVIDER_FILE),
            Self::Rtx => Some(RTX_PROVIDER_FILE),
            Self::Cpu => None,
        }
    }

    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::TensorRt => "tensorrt",
            Self::Rtx => "rtx",
            Self::Cpu => "cpu",
        }
    }

    #[must_use]
    pub fn named(word: &str) -> Option<Self> {
        FASTEST_FIRST.into_iter().find(|route| route.word() == word)
    }

    #[must_use]
    pub fn sized(self, rows: usize) -> String {
        match self {
            Self::TensorRt => format!("{}, {rows} rows at once", self.word()),
            Self::Rtx | Self::Cpu => self.word().to_owned(),
        }
    }

    pub fn slower(self) -> impl Iterator<Item = Self> {
        FASTEST_FIRST.into_iter().skip_while(move |route| *route != self).skip(1)
    }
}

impl Libraries {
    #[must_use]
    pub fn needed(&self, generation: &str) -> Vec<Needed> {
        let wanted = |library: &&Library| library.generation.is_none_or(|made_for| made_for == generation);
        let of = |wheel: &'static Wheel| {
            let needed = |library: &Library| Needed { address: wheel.address, whole: wheel.length, library: *library };
            wheel.libraries.iter().filter(wanted).map(needed)
        };
        self.wheels.iter().flat_map(of).collect()
    }

    #[must_use]
    pub fn kinds(&self) -> Vec<Vec<Needed>> {
        let mut kinds: Vec<Vec<Needed>> = self.generations.iter().map(|generation| self.needed(generation)).collect();
        kinds.dedup();
        kinds
    }

    pub fn fit(&self, gpu: &Gpu) -> Result<(), Misfit> {
        self.waits.map_or(Ok(()), |why| Err(Misfit::Waiting(why)))?;
        if gpu.hosted && !self.hosted {
            return Err(Misfit::Hosted);
        }
        gpu.belongs(self.generations)?;
        gpu.drives(self.least_driver)?;
        gpu.holds(self.memory)
    }
}

#[must_use]
pub fn routes_provided(lying: &[String]) -> Vec<ModelRoute> {
    let lies = |route: &ModelRoute| route.provider().is_some_and(|file| lying.iter().any(|name| name == file));
    FASTEST_FIRST.into_iter().filter(lies).collect()
}

#[must_use]
pub fn folder(route: ModelRoute, needed: &[Needed]) -> String {
    let mut hashing = Hashing::default();
    for Needed { address, library, .. } in needed {
        let line = format!("{address} {} {} {}\n", library.name, library.length, library.digest);
        hashing.add(line.as_bytes());
    }
    format!("{}-{}", route.word(), hashing.done())
}
