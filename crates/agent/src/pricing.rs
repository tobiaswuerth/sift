use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::formula::RECIPE_FILE;
use sift_model::libraries::ModelRoute;
use sift_model::package::{PackageWords, Trust};
use sift_model::prepared_record::libraries_hash;
use sift_model::priced::{DevicePriced, ModelPriced, PricedFor, priced};
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::known::{DeviceRead, PackageOpening, Pricer};

const PRICING: Duration = Duration::from_secs(30);

pub struct CompilersAt {
    library: PathBuf,
    providers: PathBuf,
    known: OnceLock<ContentHash>,
}

#[derive(Clone)]
pub struct PackagePricer {
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
    pub threads: u32,
    pub routes: Vec<ModelRoute>,
    pub compilers: Arc<CompilersAt>,
}

#[derive(Clone, Copy, Default)]
struct RowsTaken {
    most: u32,
    longest: u32,
}

#[derive(Default)]
struct PricedFrom {
    words: Vec<String>,
    rows: RowsTaken,
    libraries: Option<Result<ContentHash, Failure>>,
}

struct OpenedPricer {
    pricer: PackagePricer,
    read: PricedFrom,
}

const fn rowed(kind: ModelKind) -> bool {
    matches!(kind, ModelKind::Embedding | ModelKind::Ranking)
}

impl CompilersAt {
    #[must_use]
    pub const fn new(library: PathBuf, providers: PathBuf) -> Self {
        Self { library, providers, known: OnceLock::new() }
    }

    fn hash(&self, files: &dyn Files, deadline: Deadline) -> Result<ContentHash, Failure> {
        if let Some(known) = self.known.get() {
            return Ok(*known);
        }
        let found = libraries_hash(files, &self.library, &self.providers, deadline)?;
        Ok(*self.known.get_or_init(|| found))
    }
}

impl PackagePricer {
    fn list(&self, package: &PackageAt, read: &PricedFrom, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        let deadline = Deadline::within(self.clock.as_ref(), PRICING);
        let RowsTaken { most, longest } = read.rows;
        let (card, number, libraries) = match device.place {
            DevicePlace::Card(number) => (Some(device.name.as_str()), number, read.libraries.clone().transpose()?),
            DevicePlace::Processor => (None, 0, None),
        };
        let (driver, routes, threads) = (device.driver.as_str(), self.routes.as_slice(), self.threads);
        let asked = DevicePriced { card, number, libraries, driver, routes, threads };
        let (folder, name, kind) = (Path::new(&package.folder), package.hash, package.kind);
        let model = PricedFor { package: folder, name, kind, rows: most, longest };
        priced(self.files.as_ref(), &model, asked, deadline)
    }

    fn compiles(&self) -> bool {
        self.routes.contains(&ModelRoute::Rtx)
    }

    fn open(self, package: &PackageAt) -> Result<Box<dyn Pricer>, Unfit> {
        let (files, deadline) = (self.files.as_ref(), Deadline::within(self.clock.as_ref(), PRICING));
        let mut read = PricedFrom::default();
        if rowed(package.kind) {
            let words = PackageWords::open(files, Path::new(&package.folder), Trust::Name, deadline)?;
            let formula = words.formula();
            read.words = vec![RECIPE_FILE.to_owned(), formula.files.tokenizer.clone()];
            read.rows = RowsTaken { most: formula.most_rows(), longest: formula.longest_row() };
        }
        read.libraries = self.compiles().then(|| self.compilers.hash(files, deadline));
        Ok(Box::new(OpenedPricer { pricer: self, read }))
    }
}

impl Pricer for PackagePricer {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        match self.opening(package) {
            Some(opening) => opening()?.priced(package, device),
            None => self.list(package, &PricedFrom::default(), device),
        }
    }

    fn opening(&self, package: &PackageAt) -> Option<PackageOpening> {
        let (pricer, named) = (self.clone(), package.clone());
        let opens = rowed(package.kind) || self.compiles();
        opens.then(|| -> PackageOpening { Box::new(move || pricer.open(&named)) })
    }
}

impl Pricer for OpenedPricer {
    fn priced(&self, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
        let folder = Path::new(&package.folder);
        for words in &self.read.words {
            self.pricer.files.length(&folder.join(words))?;
        }
        self.pricer.list(package, &self.read, device)
    }
}
