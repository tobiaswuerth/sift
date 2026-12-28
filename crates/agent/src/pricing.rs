use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::package::{PackageWords, Trust};
use sift_model::priced::{DevicePriced, ModelPriced, PricedFor, priced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;
use sift_store::files::Files;

use crate::known::{DeviceRead, Pricer};

const PRICING: Duration = Duration::from_secs(30);

pub struct PackagePricer {
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
    pub threads: u32,
    pub prepared: bool,
}

impl Pricer for PackagePricer {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        let deadline = Deadline::within(self.clock.as_ref(), PRICING);
        let folder = Path::new(&package.folder);
        let files = self.files.as_ref();
        let rowed = matches!(package.kind, ModelKind::Embedding | ModelKind::Ranking);
        let (rows, longest) = if rowed {
            let words = PackageWords::open(files, folder, Trust::Name, deadline)?;
            (words.formula().most_rows(), words.formula().longest_row())
        } else {
            (0, 0)
        };
        let card = matches!(device.place, DevicePlace::Card(_)).then_some(device.name.as_str());
        let asked = DevicePriced { card, prepared: self.prepared, threads: self.threads };
        let model = PricedFor { package: folder, kind: package.kind, rows, longest };
        priced(files, &model, asked, deadline)
    }
}
