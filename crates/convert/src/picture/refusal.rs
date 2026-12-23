use std::fmt::Display;

use crate::fault::ConvertFault;

const CUT_PIXELS: &str = "ends before its last pixel";
const CUT_HEADER: &str = "ends within its header";
const NO_SUCH_PAGE: &str = "holds no page of that number: sync again";

pub(crate) fn cut() -> ConvertFault {
    ConvertFault::Refused(CUT_PIXELS.to_owned())
}

pub(crate) fn cut_header() -> ConvertFault {
    ConvertFault::Refused(CUT_HEADER.to_owned())
}

pub(crate) fn no_page() -> ConvertFault {
    ConvertFault::Refused(NO_SUCH_PAGE.to_owned())
}

pub(crate) fn undecoded(error: impl Display) -> ConvertFault {
    ConvertFault::Refused(format!("cannot be decoded: {error}"))
}

pub(crate) fn unsupported(held: impl Display) -> ConvertFault {
    ConvertFault::Refused(format!("holds {held}, which sift does not read: save it as PNG"))
}
