use pdfium_render::prelude::{PdfiumError, PdfiumInternalError};

use crate::fault::{ConvertFault, LOCKED};

const UNEXPLAINED: &str = "the PDF library gives no reason";
pub(super) const UNREADABLE: &str = "is not a PDF that can be read";

pub(super) fn unread(error: &PdfiumError) -> ConvertFault {
    if matches!(error, PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) {
        return ConvertFault::Refused(LOCKED.to_owned());
    }
    ConvertFault::Refused(format!("{UNREADABLE}: {}", reason(error)))
}

pub(super) fn reason(error: &PdfiumError) -> String {
    if matches!(error, PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::Unknown)) {
        return UNEXPLAINED.to_owned();
    }
    format!("{error:?}")
}
