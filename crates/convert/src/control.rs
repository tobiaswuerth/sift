use crate::kind::{Drawable, ReaderKind, Sole, spec};

const PDF: &[u8] = b"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 72 72] >> endobj
trailer << /Root 1 0 R >>
%%EOF
";
const BITMAP: &[u8] = &[
    b'B', b'M', 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 4,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 127, 127, 127, 0,
];

pub struct Control {
    pub name: &'static str,
    pub bytes: &'static [u8],
}

#[must_use]
pub fn control(name: &str) -> Control {
    let pdf = matches!(spec(name).map(|found| found.reader), Some(ReaderKind::Sole(Sole::Paged(Drawable::Pdf))));
    if pdf { Control { name: "control.pdf", bytes: PDF } } else { Control { name: "control.bmp", bytes: BITMAP } }
}
