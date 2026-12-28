use sift_convert::{Control, control};
use sift_proto::converting::{Message, Sent};

use crate::office::Tested;
use crate::pdf_kit::{drawn_of, wanted};

const LONGEST: u16 = 1540;

#[test]
fn a_control_is_a_file_of_the_kind_whose_pages_were_asked_for() {
    let cases = [
        ("scan.pdf", "control.pdf"),
        ("scans/2026/QUAY.PDF", "control.pdf"),
        ("scan.png", "control.bmp"),
        ("scan.tiff", "control.bmp"),
        ("note.eml", "control.bmp"),
        ("notes", "control.bmp"),
        ("pdf", "control.bmp"),
        ("", "control.bmp"),
    ];
    for (name, expected) in cases {
        assert_eq!(control(name).name, expected, "{name}");
    }
}

#[test]
fn the_real_reader_draws_the_one_page_of_every_control() -> Tested<()> {
    for asked in ["scan.pdf", "scan.png"] {
        let Control { name, bytes } = control(asked);
        let answers = drawn_of(name, Sent::Bytes(bytes.to_vec()), wanted("", &[1], LONGEST))?;
        let [Message::Drawn { id: 7, page }] = answers.as_slice() else { return Err(format!("{answers:?}").into()) };
        assert_eq!((page.number, page.width), (1, page.height), "{name}");
    }
    Ok(())
}
