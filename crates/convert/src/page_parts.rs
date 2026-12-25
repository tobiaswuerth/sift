pub const HEADER_END: char = '\u{2}';
pub const FOOTER_BEGIN: char = '\u{3}';
const EMPTY_LINE: &str = "\n\n";

#[derive(Default)]
pub(crate) struct PageParts {
    pub(crate) header: String,
    pub(crate) body: String,
    pub(crate) footer: String,
}

impl PageParts {
    pub(crate) fn of(text: &str) -> Self {
        let (header, rest) = text.split_once(HEADER_END).unwrap_or(("", text));
        let (body, footer) = rest.split_once(FOOTER_BEGIN).unwrap_or((rest, ""));
        let [header, body, footer] =
            [header, body, footer].map(|part| part.replace([HEADER_END, FOOTER_BEGIN], EMPTY_LINE));
        Self { header, body, footer }
    }
}
