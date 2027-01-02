use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_agent::devices::DeviceReader;
use sift_agent::known::{CardsRead, DeviceRead, DevicesRead, Pricer, SampleTaken, takes_turns};
use sift_core::held::locked;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::asks::PackageAt;
use sift_proto::worker::{ModelForm, ModelKind};

const FAKE_MEMORY: u64 = 64 << 30;
const FAKE_MODEL_BYTES: u64 = 1 << 20;
const FAKE_UNIT_SECONDS: f64 = 1e-6;
const FAKE_LOAD: Duration = Duration::from_millis(1);
const FAKE_SEATS: u32 = 4;
const ROWED_SIZE: u32 = 1 << 20;
const FAKE_PROCESSOR: &str = "the fake processor";

#[derive(Clone)]
pub struct FakeDevices(Arc<Mutex<Vec<DeviceRead>>>);

impl Default for FakeDevices {
    fn default() -> Self {
        let processor = DeviceRead {
            place: DevicePlace::Processor,
            name: FAKE_PROCESSOR.to_owned(),
            driver: String::new(),
            total: FAKE_MEMORY,
            free: FAKE_MEMORY,
        };
        Self(Arc::new(Mutex::new(vec![processor])))
    }
}

impl FakeDevices {
    pub fn set(&self, devices: Vec<DeviceRead>) {
        *locked(&self.0) = devices;
    }
}

impl DeviceReader for FakeDevices {
    fn first(&mut self) -> DevicesRead {
        let mut devices = locked(&self.0).clone();
        devices.retain(|device| device.place == DevicePlace::Processor);
        DevicesRead { devices, cards: CardsRead::Awaited, processor: SampleTaken::Missed }
    }

    fn read(&mut self) -> DevicesRead {
        DevicesRead { devices: locked(&self.0).clone(), cards: CardsRead::Done, processor: SampleTaken::Fresh }
    }
}

#[derive(Clone, Debug)]
pub struct FakePricer {
    pub bytes: u64,
    pub each: f64,
    pub load: Duration,
    pub seats: u32,
    pub refused: Option<String>,
    pub refuses_alone: Option<ModelKind>,
}

impl Default for FakePricer {
    fn default() -> Self {
        Self {
            bytes: FAKE_MODEL_BYTES,
            each: FAKE_UNIT_SECONDS,
            load: FAKE_LOAD,
            seats: FAKE_SEATS,
            refused: None,
            refuses_alone: None,
        }
    }
}

impl Pricer for FakePricer {
    fn priced(&self, package: &PackageAt, _device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        let meant = self.refuses_alone.is_none_or(|kind| kind == package.kind);
        if let Some(reason) = self.refused.as_ref().filter(|_| meant) {
            return Err(Unfit::Config(reason.clone()));
        }
        let size = if takes_turns(package.kind) { self.seats } else { ROWED_SIZE };
        let form = ModelForm::Graph { threads: 1 };
        let priced =
            FormPriced { form, size, bytes: self.bytes, each: self.each, load: self.load, preparing: Duration::ZERO };
        Ok(ModelPriced { forms: vec![priced], withheld: None })
    }
}
