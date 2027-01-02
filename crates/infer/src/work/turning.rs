use sift_proto::calls::{AnswerWork, CallHead, CropAsked};
use sift_proto::page::Picture;

use crate::session::Breakdown;
use crate::work::desk::{CropRead, DecoderDesk};
use crate::work::held::{HeldModel, ModelShelf};
use crate::work::page_desk::{PageDesk, PageGiven, PageJob, PageOutlined, PagesTurned};
use crate::work::pictures::{PictureJob, PictureMade, PictureRefused};

pub(crate) struct TurnAnswer {
    pub(crate) call: u64,
    pub(crate) micros: u64,
    pub(crate) work: AnswerWork,
}

#[derive(Default)]
pub(crate) struct TurnMade {
    pub(crate) answers: Vec<TurnAnswer>,
    pub(crate) jobs: Vec<PageJob>,
    pub(crate) lineless: Vec<u64>,
}

fn alone<T>(asked: Vec<T>, otherwise: PictureRefused) -> Result<T, PictureRefused> {
    <[T; 1]>::try_from(asked).map(|[one]| one).map_err(|_others| otherwise)
}

fn held(shelf: &mut ModelShelf, model: u32) -> Result<&mut HeldModel, PictureRefused> {
    shelf.model(model).ok_or(PictureRefused::NotHeld)
}

fn pages_of(held: &mut HeldModel) -> Result<&mut PageDesk, PictureRefused> {
    if let HeldModel::Pages(desk) = held { Ok(desk) } else { Err(PictureRefused::OtherWork) }
}

fn decoder_of(held: &mut HeldModel) -> Result<&mut DecoderDesk, PictureRefused> {
    if let HeldModel::Decoder(desk) = held { Ok(desk) } else { Err(PictureRefused::OtherWork) }
}

pub(crate) fn page(
    shelf: &mut ModelShelf,
    head: CallHead,
    pages: Vec<Picture>,
    lines: Option<u32>,
) -> Result<PictureJob, PictureRefused> {
    let picture = alone(pages, PictureRefused::PagesAtOnce)?;
    if let Some(lines) = lines
        && !matches!(held(shelf, lines)?, HeldModel::Lines(_))
    {
        return Err(PictureRefused::NotHeld);
    }
    let desk = pages_of(held(shelf, head.model)?)?;
    let given = PageGiven { call: head.id, picture, lines };
    Ok(PictureJob::Page(desk.asked(given)))
}

pub(crate) fn crop(
    shelf: &mut ModelShelf,
    head: CallHead,
    crops: Vec<CropAsked>,
) -> Result<PictureJob, PictureRefused> {
    let crop = alone(crops, PictureRefused::CropsAtOnce)?;
    let desk = decoder_of(held(shelf, head.model)?)?;
    if desk.takes(&crop) { Ok(PictureJob::Crop(desk.asked(head.id, crop))) } else { Err(PictureRefused::Unfit) }
}

pub(crate) fn take(held: &mut HeldModel, call: u64, made: PictureMade) -> Result<(), PictureRefused> {
    match made {
        PictureMade::Page(page) => pages_of(held)?.take(page),
        PictureMade::Crop(crop) => decoder_of(held)?.admit(call, crop),
    }
    Ok(())
}

fn outlined(turned: PagesTurned) -> TurnMade {
    let PagesTurned { outlined, jobs, lineless } = turned;
    let answer = |page: PageOutlined| {
        let PageOutlined { call, regions, micros } = page;
        TurnAnswer { call, micros, work: AnswerWork::Outlined { pages: vec![regions] } }
    };
    TurnMade { answers: outlined.into_iter().map(answer).collect(), jobs, lineless }
}

pub(crate) fn turn(shelf: &mut ModelShelf, model: u32) -> Option<Result<TurnMade, Breakdown>> {
    let wanted = match shelf.model(model)? {
        HeldModel::Pages(desk) => desk.lines_wanted(),
        HeldModel::Decoder(desk) => {
            let written = |done: CropRead| {
                let CropRead { call, text } = done;
                TurnAnswer { call, micros: 0, work: AnswerWork::Written { texts: vec![text] } }
            };
            let answers =
                |read: Vec<_>| TurnMade { answers: read.into_iter().map(written).collect(), ..TurnMade::default() };
            return Some(desk.turn().map(answers));
        }
        HeldModel::Rows(_) | HeldModel::Searched | HeldModel::Lines(_) => return None,
    };
    let mut lining = wanted.and_then(|lines| shelf.take(lines).map(|shelved| (lines, shelved)));
    let reader = lining
        .as_mut()
        .and_then(|(_, shelved)| if let HeldModel::Lines(reader) = &mut shelved.held { Some(reader) } else { None });
    let turned = if let Some(HeldModel::Pages(desk)) = shelf.model(model) { Some(desk.turn(reader)) } else { None };
    if let Some((lines, shelved)) = lining {
        shelf.put(lines, shelved);
    }
    turned.map(|turned| turned.map(outlined))
}
