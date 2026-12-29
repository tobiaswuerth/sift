use std::sync::Arc;

use sift_encode::paging::{PageModels, RegionTexts, RegionWritten};
use sift_encode::{CallShape, Decoder, ModelSeam, ModelStanding, ModelTold, Outliner, Submitted, WorkerFault};
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::reader::{ReaderFake, has_place, reading_model};
use crate::seam::FakeSeam;

const READING_LONGEST: u32 = 8192;
const ONE_AT_A_TIME: CallShape = CallShape { size: 1, rows: 1 };

pub struct FakePageModel {
    seam: FakeSeam,
    reader: Arc<ReaderFake>,
}

pub type FakeOutliner = FakePageModel;

pub type FakeDecoder = FakePageModel;

const fn told() -> fn() -> ModelTold {
    || ModelTold { package: reading_model(), width: 0, longest: READING_LONGEST }
}

#[must_use]
pub fn outliner(fake: &Arc<ReaderFake>) -> FakeOutliner {
    let placed = Arc::clone(fake);
    let seam = FakeSeam::gated(told()(), ONE_AT_A_TIME, Box::new(move || has_place(&placed)));
    FakePageModel { seam, reader: Arc::clone(fake) }
}

#[must_use]
pub fn decoder(fake: &Arc<ReaderFake>) -> FakeDecoder {
    FakePageModel { seam: FakeSeam::new(told()(), ONE_AT_A_TIME), reader: Arc::clone(fake) }
}

#[must_use]
pub fn looker(fake: &Arc<ReaderFake>) -> Arc<PageModels> {
    let (outliner, reader) = (Arc::new(outliner(fake)), Arc::new(decoder(fake)));
    Arc::new(PageModels { outliner, reader, describer: None, lined: true })
}

pub fn read_through(models: &PageModels, picture: &Picture) -> Result<PageText, WorkerFault> {
    let regions = models.outliner.outline(vec![picture.clone()])?.finish()?.pop().unwrap_or_default();
    let (outline, mut written) = (models.outline(picture, regions), RegionTexts::new());
    for (place, region) in outline.regions.iter().enumerate() {
        let Some((task, picture)) = region.owed.zip(picture.cropped(&region.corners)) else { continue };
        match models.decoder(task).write(CropAsked { task, picture }).and_then(Submitted::finish) {
            Ok(text) => drop(written.insert(place, RegionWritten { described: models.describes(task), text })),
            Err(WorkerFault::Refused(_)) => {}
            Err(fault) => return Err(fault),
        }
    }
    Ok(outline.joined(&written))
}

impl FakePageModel {
    #[must_use]
    pub const fn seam(&self) -> &FakeSeam {
        &self.seam
    }
}

impl ModelSeam for FakePageModel {
    fn told(&self) -> ModelTold {
        self.seam.told()
    }

    fn standing(&self) -> ModelStanding {
        self.seam.standing()
    }
}

impl Outliner for FakePageModel {
    fn outline(&self, pages: Vec<Picture>) -> Result<Submitted<Vec<Vec<OutlinedRegion>>>, WorkerFault> {
        let outlined: Result<Vec<_>, _> = pages.iter().map(|page| self.reader.outlined(page)).collect();
        Ok(Submitted::new(move || outlined))
    }
}

impl Decoder for FakePageModel {
    fn write(&self, crop: CropAsked) -> Result<Submitted<PageText>, WorkerFault> {
        let written = self.reader.written(&crop).ok_or(WorkerFault::Crowded)?;
        Ok(Submitted::new(move || written))
    }
}
