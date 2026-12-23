use sift_convert::ConverterKind;

use crate::html_text::prose;
use crate::office::{Files, Tested, convert};

const EXTENSIONS: &[Expected] = &[
    Expected { extension: "rtf", name: "rich-text", version: 6 },
    Expected { extension: "ipynb", name: "notebook", version: 4 },
    Expected { extension: "mhtml", name: "saved-page", version: 6 },
    Expected { extension: "mht", name: "saved-page", version: 6 },
    Expected { extension: "odt", name: "open-text", version: 4 },
    Expected { extension: "ott", name: "open-text", version: 4 },
    Expected { extension: "fodt", name: "open-text", version: 4 },
    Expected { extension: "ods", name: "open-sheet", version: 4 },
    Expected { extension: "ots", name: "open-sheet", version: 4 },
    Expected { extension: "fods", name: "open-sheet", version: 4 },
    Expected { extension: "odp", name: "open-deck", version: 4 },
    Expected { extension: "otp", name: "open-deck", version: 4 },
    Expected { extension: "fodp", name: "open-deck", version: 4 },
];
const OPEN_TEXT: &str = concat!(
    "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
    "xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\">",
    "<office:body><office:text><text:p>Harbor plan</text:p></office:text></office:body>",
    "</office:document-content>",
);

struct Expected {
    extension: &'static str,
    name: &'static str,
    version: u64,
}

#[test]
fn every_new_extension_names_its_kind_and_version_in_any_case_and_does_not_nest() {
    for expected in EXTENSIONS {
        let kind = Some(ConverterKind { name: expected.name.to_owned(), version: expected.version, nests: false });
        let mut mixed = expected.extension.to_owned();
        if let Some(first) = mixed.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        for extension in [expected.extension.to_owned(), expected.extension.to_ascii_uppercase(), mixed] {
            assert_eq!(sift_convert::kind(&format!("file.{extension}")), kind, "{extension}");
        }
    }
}

#[test]
fn a_name_that_goes_on_after_a_new_extension_has_no_kind() {
    let names = EXTENSIONS.iter().map(|expected| sift_convert::kind(&format!("a.{}.bak", expected.extension)));
    assert_eq!(names.collect::<Vec<_>>(), vec![None; EXTENSIONS.len()]);
}

#[test]
fn a_rich_text_file_reaches_its_reader() -> Tested<()> {
    assert_eq!(convert("a.rtf", br"{\rtf1 Harbor plan\par}".to_vec())?, [prose("Harbor plan")]);
    Ok(())
}

#[test]
fn an_open_document_file_reaches_its_reader() -> Tested<()> {
    let bytes = Files::new().with("content.xml", OPEN_TEXT).zipped()?;
    assert_eq!(convert("a.odt", bytes)?, [prose("Harbor plan")]);
    Ok(())
}
