use sift_core::num::wide;
use sift_core::page::{DecoderTask, PageEnd};
use sift_core::page_bounds::CORNER_NUMBERS;
use sift_core::wire::{Damaged, Reader, Writer, flag};

use crate::block::read_listed;
use crate::floats::{read_floats, write_floats};
use crate::page::{Picture, read_picture, write_picture};
use crate::reading::{MOST_PAGE_TEXT, PageText};

pub const MOST_ROWS: u64 = 1 << 16;
pub const MOST_ROW_TOKENS: u64 = 1 << 16;
pub const MOST_OUTLINED: u64 = 64;
pub const MOST_REGIONS: u64 = 1 << 12;
pub const MOST_CROPS: u64 = 1 << 8;
pub const MOST_REGION_LABEL: usize = 64;

const WORK_ENCODE: u8 = 0;
const WORK_RANK: u8 = 1;
const WORK_OUTLINE: u8 = 2;
const WORK_READ: u8 = 3;
const WORK_DESCRIBE: u8 = 4;

const ANSWER_VECTORS: u8 = 0;
const ANSWER_SCORES: u8 = 1;
const ANSWER_OUTLINED: u8 = 2;
const ANSWER_WRITTEN: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallHead {
    pub id: u64,
    pub model: u32,
    pub search: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CropAsked {
    pub task: DecoderTask,
    pub picture: Picture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallWork {
    Encode { rows: Vec<Vec<u32>> },
    Rank { pairs: Vec<Vec<u32>> },
    Outline { pages: Vec<Picture>, lines: Option<u32> },
    Read { crops: Vec<CropAsked> },
    Describe { crops: Vec<Picture> },
}

impl CallWork {
    #[must_use]
    pub fn units(&self) -> u64 {
        let pieces = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
        match self {
            Self::Encode { rows } | Self::Rank { pairs: rows } => {
                let longest = rows.iter().map(Vec::len).max().unwrap_or(0);
                pieces(rows.len().saturating_mul(longest))
            }
            Self::Outline { pages, .. } | Self::Describe { crops: pages } => pieces(pages.len()),
            Self::Read { crops } => pieces(crops.len()),
        }
    }

    #[must_use]
    pub fn pieces(&self) -> u32 {
        let count = match self {
            Self::Encode { rows } | Self::Rank { pairs: rows } => rows.len(),
            Self::Outline { pages, .. } | Self::Describe { crops: pages } => pages.len(),
            Self::Read { crops } => crops.len(),
        };
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    #[must_use]
    pub fn picture_bytes(&self) -> u64 {
        let weigh = |pictures: &[Picture]| pictures.iter().map(Picture::bytes).fold(0, u64::saturating_add);
        match self {
            Self::Encode { .. } | Self::Rank { .. } => 0,
            Self::Outline { pages, .. } | Self::Describe { crops: pages } => weigh(pages),
            Self::Read { crops } => crops.iter().map(|crop| crop.picture.bytes()).fold(0, u64::saturating_add),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelCall {
    pub head: CallHead,
    pub work: CallWork,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutlinedRegion {
    pub label: String,
    pub corners: [f32; CORNER_NUMBERS],
    pub text: String,
    pub owed: Option<DecoderTask>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AnswerWork {
    Vectors { width: u32, values: Vec<f32> },
    Scores { values: Vec<f32> },
    Outlined { pages: Vec<Vec<OutlinedRegion>> },
    Written { texts: Vec<PageText> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelAnswer {
    pub id: u64,
    pub micros: u64,
    pub work: AnswerWork,
}

fn write_rows(writer: &mut Writer, rows: &[Vec<u32>]) {
    writer.number(wide(rows.len()));
    for row in rows {
        writer.number(wide(row.len()));
        for token in row {
            writer.number(u64::from(*token));
        }
    }
}

fn read_rows(reader: &mut Reader<'_>) -> Result<Vec<Vec<u32>>, Damaged> {
    let row = |held: &mut Reader<'_>| read_listed(held, MOST_ROW_TOKENS, Reader::small);
    read_listed(reader, MOST_ROWS, row)
}

fn write_pictures(writer: &mut Writer, pictures: &[Picture]) {
    writer.number(wide(pictures.len()));
    for picture in pictures {
        write_picture(writer, picture);
    }
}

pub(crate) fn write_call(writer: &mut Writer, call: &ModelCall) {
    writer.number(call.head.id);
    writer.number(u64::from(call.head.model));
    writer.byte(u8::from(call.head.search));
    match &call.work {
        CallWork::Encode { rows } => {
            writer.byte(WORK_ENCODE);
            write_rows(writer, rows);
        }
        CallWork::Rank { pairs } => {
            writer.byte(WORK_RANK);
            write_rows(writer, pairs);
        }
        CallWork::Outline { pages, lines } => {
            writer.byte(WORK_OUTLINE);
            write_pictures(writer, pages);
            writer.byte(u8::from(lines.is_some()));
            writer.number(u64::from(lines.unwrap_or_default()));
        }
        CallWork::Read { crops } => {
            writer.byte(WORK_READ);
            writer.number(wide(crops.len()));
            for crop in crops {
                writer.byte(crop.task.tag());
                write_picture(writer, &crop.picture);
            }
        }
        CallWork::Describe { crops } => {
            writer.byte(WORK_DESCRIBE);
            write_pictures(writer, crops);
        }
    }
}

fn read_crop(reader: &mut Reader<'_>) -> Result<CropAsked, Damaged> {
    Ok(CropAsked { task: DecoderTask::of(reader.byte()?)?, picture: read_picture(reader)? })
}

fn read_work(reader: &mut Reader<'_>) -> Result<CallWork, Damaged> {
    match reader.byte()? {
        WORK_ENCODE => Ok(CallWork::Encode { rows: read_rows(reader)? }),
        WORK_RANK => Ok(CallWork::Rank { pairs: read_rows(reader)? }),
        WORK_OUTLINE => {
            let pages = read_listed(reader, MOST_OUTLINED, read_picture)?;
            let (with_lines, model) = (flag(reader)?, reader.small()?);
            Ok(CallWork::Outline { pages, lines: with_lines.then_some(model) })
        }
        WORK_READ => Ok(CallWork::Read { crops: read_listed(reader, MOST_CROPS, read_crop)? }),
        WORK_DESCRIBE => Ok(CallWork::Describe { crops: read_listed(reader, MOST_CROPS, read_picture)? }),
        _ => Err(Damaged),
    }
}

pub(crate) fn read_call(reader: &mut Reader<'_>) -> Result<ModelCall, Damaged> {
    let head = CallHead { id: reader.number()?, model: reader.small()?, search: flag(reader)? };
    Ok(ModelCall { head, work: read_work(reader)? })
}

fn write_region(writer: &mut Writer, region: &OutlinedRegion) {
    writer.text(&region.label);
    write_floats(writer, &region.corners);
    writer.text(&region.text);
    writer.byte(u8::from(region.owed.is_some()));
    writer.byte(region.owed.map_or(0, DecoderTask::tag));
}

fn read_region(reader: &mut Reader<'_>) -> Result<OutlinedRegion, Damaged> {
    let label = reader.text()?;
    let corners: [f32; CORNER_NUMBERS] = read_floats(reader)?.try_into().map_err(|_extra: Vec<f32>| Damaged)?;
    let text = reader.text()?;
    let (due, task) = (flag(reader)?, reader.byte()?);
    let owed = if due { Some(DecoderTask::of(task)?) } else { None };
    let sound = label.len() <= MOST_REGION_LABEL
        && wide(text.len()) <= MOST_PAGE_TEXT
        && corners.iter().all(|at| at.is_finite());
    if sound {
        Ok(OutlinedRegion { label: label.to_owned(), corners, text: text.to_owned(), owed })
    } else {
        Err(Damaged)
    }
}

pub fn write_outline(writer: &mut Writer, regions: &[OutlinedRegion]) {
    writer.number(wide(regions.len()));
    for region in regions {
        write_region(writer, region);
    }
}

pub fn read_outline(reader: &mut Reader<'_>) -> Result<Vec<OutlinedRegion>, Damaged> {
    read_listed(reader, MOST_REGIONS, read_region)
}

fn write_texts(writer: &mut Writer, texts: &[PageText]) {
    writer.number(wide(texts.len()));
    for written in texts {
        writer.byte(written.end.tag());
        writer.text(&written.text);
    }
}

fn read_text(reader: &mut Reader<'_>) -> Result<PageText, Damaged> {
    let end = PageEnd::of(reader.byte()?)?;
    let text = reader.text()?;
    if wide(text.len()) > MOST_PAGE_TEXT { Err(Damaged) } else { Ok(PageText { text: text.to_owned(), end }) }
}

pub(crate) fn write_answer(writer: &mut Writer, answer: &ModelAnswer) {
    writer.number(answer.id);
    writer.number(answer.micros);
    match &answer.work {
        AnswerWork::Vectors { width, values } => {
            writer.byte(ANSWER_VECTORS);
            writer.number(u64::from(*width));
            write_floats(writer, values);
        }
        AnswerWork::Scores { values } => {
            writer.byte(ANSWER_SCORES);
            write_floats(writer, values);
        }
        AnswerWork::Outlined { pages } => {
            writer.byte(ANSWER_OUTLINED);
            writer.number(wide(pages.len()));
            for regions in pages {
                write_outline(writer, regions);
            }
        }
        AnswerWork::Written { texts } => {
            writer.byte(ANSWER_WRITTEN);
            write_texts(writer, texts);
        }
    }
}

pub(crate) fn read_answer(reader: &mut Reader<'_>) -> Result<ModelAnswer, Damaged> {
    let (id, micros) = (reader.number()?, reader.number()?);
    let work = match reader.byte()? {
        ANSWER_VECTORS => AnswerWork::Vectors { width: reader.small()?, values: read_floats(reader)? },
        ANSWER_SCORES => AnswerWork::Scores { values: read_floats(reader)? },
        ANSWER_OUTLINED => AnswerWork::Outlined { pages: read_listed(reader, MOST_OUTLINED, read_outline)? },
        ANSWER_WRITTEN => AnswerWork::Written { texts: read_listed(reader, MOST_CROPS, read_text)? },
        _ => return Err(Damaged),
    };
    Ok(ModelAnswer { id, micros, work })
}
