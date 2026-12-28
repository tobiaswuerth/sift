use sift_core::page::PageEnd;

pub const MOST_PAGE_TEXT: u64 = 256 << 10;
pub const SCAN_LONGEST: u16 = 16_384;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageText {
    pub text: String,
    pub end: PageEnd,
}

impl PageText {
    #[must_use]
    pub fn lettered(&self) -> bool {
        self.text.contains(char::is_alphanumeric)
    }
}
