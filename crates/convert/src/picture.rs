mod refusal;
mod size;
mod ink;
mod shrinking;
mod signs;
mod turning;
mod canvas;
mod jpeg_frame;
mod jpeg_file;
mod png_file;
mod gif_file;
mod webp_frame;
mod webp_file;
mod tiff_weight;
mod tiff_source;
mod tiff_file;
mod bmp_head;
mod bmp_runs;
mod bmp_file;

use sift_core::num::thin;
use sift_core::page::{PageToRead, PageView, ReadingCause};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::{Body, Readout};

use crate::drawing::{GivePage, give_each};
use crate::fault::{ConvertFault, guarded};
use crate::pages::{LostPage, counted, gap};
use crate::picture::canvas::ONLY_PAGE;
use crate::picture::refusal::no_page;
use crate::picture::size::PictureSize;

const NO_PICTURE: &str = "is no picture of a format sift reads: PNG, JPEG, GIF, WebP, TIFF or BMP";
const CONTAINER: &[u8] = b"RIFF";
const WEBP_NAME: &[u8] = b"WEBP";
const WEBP_PLACE: usize = 8;
const LEAST_READ_SIDE: u32 = 200;

#[derive(Clone, Copy)]
enum PictureFormat {
    One(OnePicture),
    Tiff,
}

#[derive(Clone, Copy)]
enum OnePicture {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
}

struct Signature {
    begins: &'static [u8],
    format: PictureFormat,
}

const SIGNATURES: [Signature; 9] = [
    Signature { begins: b"\x89PNG\r\n\x1a\n", format: PictureFormat::One(OnePicture::Png) },
    Signature { begins: b"\xff\xd8\xff", format: PictureFormat::One(OnePicture::Jpeg) },
    Signature { begins: b"GIF87a", format: PictureFormat::One(OnePicture::Gif) },
    Signature { begins: b"GIF89a", format: PictureFormat::One(OnePicture::Gif) },
    Signature { begins: b"II\x2a\0", format: PictureFormat::Tiff },
    Signature { begins: b"MM\0\x2a", format: PictureFormat::Tiff },
    Signature { begins: b"II\x2b\0", format: PictureFormat::Tiff },
    Signature { begins: b"MM\0\x2b", format: PictureFormat::Tiff },
    Signature { begins: b"BM", format: PictureFormat::One(OnePicture::Bmp) },
];

impl OnePicture {
    fn sized(self, bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
        let sized = match self {
            Self::Png => png_file::sized,
            Self::Jpeg => jpeg_file::sized,
            Self::Gif => gif_file::sized,
            Self::Webp => webp_file::sized,
            Self::Bmp => bmp_file::sized,
        };
        sized(bytes)
    }

    fn drawn(self, bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
        let drawn = match self {
            Self::Png => png_file::drawn,
            Self::Jpeg => jpeg_file::drawn,
            Self::Gif => gif_file::drawn,
            Self::Webp => webp_file::drawn,
            Self::Bmp => bmp_file::drawn,
        };
        drawn(bytes, longest)
    }
}

fn format(bytes: &[u8]) -> Result<PictureFormat, ConvertFault> {
    if bytes.starts_with(CONTAINER) && bytes.get(WEBP_PLACE..).is_some_and(|rest| rest.starts_with(WEBP_NAME)) {
        return Ok(PictureFormat::One(OnePicture::Webp));
    }
    let named = SIGNATURES.iter().find(|signature| bytes.starts_with(signature.begins));
    named.map(|signature| signature.format).ok_or_else(|| ConvertFault::Refused(NO_PICTURE.to_owned()))
}

fn size(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    match format(bytes)? {
        PictureFormat::One(picture) => picture.sized(bytes),
        PictureFormat::Tiff => tiff_file::sized(bytes),
    }
}

pub(crate) fn is_small(bytes: &[u8]) -> bool {
    guarded(|| size(bytes)).is_ok_and(|size| size.width.min(size.height) < LEAST_READ_SIDE)
}

pub(crate) fn read(bytes: &[u8]) -> Result<Readout, ConvertFault> {
    let pages = match format(bytes)? {
        PictureFormat::One(picture) => vec![picture.sized(bytes).map(drop)],
        PictureFormat::Tiff => tiff_file::pages(bytes)?,
    };
    let count = thin(pages.len());
    let (mut lost, mut to_read) = (Vec::new(), Vec::new());
    for (number, page) in (ONLY_PAGE..).zip(pages) {
        match page {
            Ok(()) => to_read.push(PageToRead::whole(number, ReadingCause::Wordless)),
            Err(fault) => lost.push(LostPage { number, cause: fault.to_string() }),
        }
    }
    if let (true, Some(first)) = (to_read.is_empty(), lost.first()) {
        return Err(ConvertFault::Refused(first.cause.clone()));
    }
    Ok(Readout {
        name: String::new(),
        fields: counted(count, thin(to_read.len()), &lost),
        body: Body::Blocks(gap(&lost, count, "picture").into_iter().collect()),
        to_read,
        source: None,
    })
}

pub(crate) fn draw(bytes: &[u8], wanted: &PagesWanted, give: &mut GivePage<'_>) -> Result<(), ConvertFault> {
    let picture = match format(bytes)? {
        PictureFormat::Tiff => return tiff_file::draw(bytes, wanted, give),
        PictureFormat::One(picture) => picture,
    };
    give_each(wanted, give, |view| {
        if *view == PageView::whole(ONLY_PAGE) {
            guarded(|| picture.drawn(bytes, wanted.longest))
        } else {
            Err(no_page())
        }
    });
    Ok(())
}
