use std::io::Cursor;

use sift_core::num::far;
use sift_fetch::transport::{Arrival, Download, Served, Transport as _, Unreached};
use sift_model::gpu::Gpu;
use sift_model::libraries::{Libraries, Library, ModelRoute, Packing, Wheel};
use sift_model::supplied::HERE;
use sift_model::terms::LicenceTerms;
use sift_testkit::depot::Depot;

const ENGINE_AT: &str = "https://example.org/wheels/engine.whl";
pub(crate) const PROVIDER_AT: &str = "https://example.org/wheels/provider.whl";
const ENGINE_WHEEL: &[u8] =
    b"PK You may use the engine. PK the engine PK a builder for sm89 PK a builder for sm120 PK ";
const PROVIDER_WHEEL: &[u8] = b"PK the provider PK ";
pub(crate) const ENGINE_LICENCE: &str = "Harbour-Engine";
pub(crate) const PROVIDER_LICENCE: &str = "Harbour-Provider";
pub(crate) const ENGINE_TEXT: &str = "You may use the engine.";
pub(crate) const ENGINE_MARK: &str = "5e7a131b854b85d082d52f6a7d682c4904b004fed19eae83adea9802f01f4ee8";

const LICENCE_TEXT: Library = Library {
    name: "licences/engine.txt",
    first: 3,
    packed: 23,
    length: 23,
    digest: "5e7a131b854b85d082d52f6a7d682c4904b004fed19eae83adea9802f01f4ee8",
    generation: None,
    packing: Packing::Stored,
};
const ENGINE: Library = Library {
    name: "engine.bin",
    first: 30,
    packed: 10,
    length: 10,
    digest: "5f294fa4173e6f903fa3319dd4c67ae5a9ff48f94835e07cbbfb4447f789e174",
    generation: None,
    packing: Packing::Stored,
};
const OLD_BUILDER: Library = Library {
    name: "builder_sm89.bin",
    first: 44,
    packed: 18,
    length: 18,
    digest: "7ac01d5f9846f881723672aea4f2d64c01ef443214f2acb29d1c87726bfa5660",
    generation: Some("sm89"),
    packing: Packing::Stored,
};
const NEW_BUILDER: Library = Library {
    name: "builder_sm120.bin",
    first: 66,
    packed: 19,
    length: 19,
    digest: "dbb7d456404253ef2463c20326c6cb7ec0b6cc10ad4316a24dcf34ab6942d3c0",
    generation: Some("sm120"),
    packing: Packing::Stored,
};
const PROVIDER: Library = Library {
    name: "provider.bin",
    first: 3,
    packed: 12,
    length: 12,
    digest: "42658b9223baf14855095daa5ff8d7abf9b7be1c40f28463158cd66fdf9c5a41",
    generation: None,
    packing: Packing::Stored,
};

pub(crate) const TABLES: &[Libraries] = &[
    Libraries {
        route: ModelRoute::Rtx,
        system: HERE,
        speed: 200_000,
        memory: 2_000_000_000,
        least_driver: "580.88",
        generations: &["sm89", "sm120"],
        hosted: false,
        waits: None,
        wheels: &[Wheel {
            address: PROVIDER_AT,
            length: 19,
            terms: LicenceTerms {
                name: PROVIDER_LICENCE,
                publisher: "Harbour Works",
                page: "https://example.org/provider-licence",
                text: None,
                remark: Some("The package holds no licence text"),
            },
            libraries: &[PROVIDER],
        }],
    },
    Libraries {
        route: ModelRoute::TensorRt,
        system: HERE,
        speed: 300_000,
        memory: 15_000_000_000,
        least_driver: "580",
        generations: &["sm89", "sm120"],
        hosted: true,
        waits: None,
        wheels: &[Wheel {
            address: ENGINE_AT,
            length: 89,
            terms: LicenceTerms {
                name: ENGINE_LICENCE,
                publisher: "Harbour Works",
                page: "https://example.org/engine-licence",
                text: Some("licences/engine.txt"),
                remark: Some("It lets the software tell its maker what this machine is"),
            },
            libraries: &[ENGINE, LICENCE_TEXT, OLD_BUILDER, NEW_BUILDER],
        }],
    },
];

pub(crate) fn gpu(gigabytes: u64, generation: &str) -> Gpu {
    Gpu {
        name: "Harbour RTX".to_owned(),
        driver: "591.44".to_owned(),
        memory: gigabytes.saturating_mul(1_000_000_000),
        generation: generation.to_owned(),
        hosted: false,
    }
}

pub(crate) fn served(depot: &Depot, asked: &Download<'_>) -> Result<Arrival, Unreached> {
    let Some(slice) = asked.slice else { return depot.ask(asked) };
    let wheel = if asked.address == ENGINE_AT { ENGINE_WHEEL } else { PROVIDER_WHEEL };
    let first = far(slice.first);
    let part = wheel.iter().copied().skip(first).take(far(asked.length)).skip(far(asked.from));
    Ok(Arrival { answered: Served::Part { from: asked.from }, body: Box::new(Cursor::new(part.collect::<Vec<u8>>())) })
}
