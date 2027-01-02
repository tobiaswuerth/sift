use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::RECIPE_FILE;
use sift_model::libraries::ModelRoute;
use sift_model::package::{PackageWords, Trust};
use sift_model::priced::{DevicePriced, ModelPriced, PricedFor, priced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;
use sift_store::files::Files;

use crate::known::{DeviceRead, PackageOpening, Pricer};

const PRICING: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct PackagePricer {
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
    pub threads: u32,
    pub routes: Vec<ModelRoute>,
}

#[derive(Clone, Copy, Default)]
struct RowsTaken {
    most: u32,
    longest: u32,
}

struct RowedPricer {
    pricer: PackagePricer,
    tokenizer: String,
    rows: RowsTaken,
}

impl PackagePricer {
    fn list(&self, package: &PackageAt, rows: RowsTaken, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        let deadline = Deadline::within(self.clock.as_ref(), PRICING);
        let card = matches!(device.place, DevicePlace::Card(_)).then_some(device.name.as_str());
        let asked = DevicePriced { card, driver: &device.driver, routes: &self.routes, threads: self.threads };
        let RowsTaken { most, longest } = rows;
        let model = PricedFor { package: Path::new(&package.folder), kind: package.kind, rows: most, longest };
        priced(self.files.as_ref(), &model, asked, deadline)
    }

    fn open(self, folder: &Path) -> Result<Box<dyn Pricer>, Unfit> {
        let deadline = Deadline::within(self.clock.as_ref(), PRICING);
        let words = PackageWords::open(self.files.as_ref(), folder, Trust::Name, deadline)?;
        let formula = words.formula();
        let rows = RowsTaken { most: formula.most_rows(), longest: formula.longest_row() };
        Ok(Box::new(RowedPricer { tokenizer: formula.files.tokenizer.clone(), rows, pricer: self }))
    }
}

impl Pricer for PackagePricer {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        match self.opening(package) {
            Some(opening) => opening()?.priced(package, device),
            None => self.list(package, RowsTaken::default(), device),
        }
    }

    fn opening(&self, package: &PackageAt) -> Option<PackageOpening> {
        if !matches!(package.kind, ModelKind::Embedding | ModelKind::Ranking) {
            return None;
        }
        let (pricer, folder) = (self.clone(), PathBuf::from(&package.folder));
        Some(Box::new(move || pricer.open(&folder)))
    }
}

impl Pricer for RowedPricer {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        let folder = Path::new(&package.folder);
        for words in [RECIPE_FILE, &self.tokenizer] {
            self.pricer.files.length(&folder.join(words))?;
        }
        self.pricer.list(package, self.rows, device)
    }
}
