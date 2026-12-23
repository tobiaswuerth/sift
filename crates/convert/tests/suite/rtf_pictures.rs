use sift_proto::block::Piece;

use crate::html_text::prose;
use crate::office::{Tested, convert};

fn rich(body: &str) -> Tested<Vec<Piece>> {
    convert("letter.rtf", format!("{{\\rtf1\\ansi {body}}}").into_bytes())
}

fn told(name: &str, value: &str) -> String {
    format!("{{\\sp{{\\sn {name}}}{{\\sv {value}}}}}")
}

fn pictured(properties: &str) -> String {
    format!(
        "{{\\*\\shppict{{\\pict{{\\*\\picprop\\shplid1025{properties}}}\\pngblip\\bliptag1 89504e470d0a}}}}\
         {{\\nonshppict{{\\pict\\wmetafile8 0100090000}}}}"
    )
}

fn shaped(properties: &str) -> String {
    format!("{{\\shp{{\\*\\shpinst\\shpleft1{properties}}}{{\\shprslt\\par fallback}}}}")
}

#[test]
fn a_picture_in_a_line_gives_its_description_after_the_paragraph_and_its_bytes_nothing() -> Tested<()> {
    let picture = pictured(&[told("wzName", "Picture 1"), told("wzDescription", "A blue pier")].concat());
    let expected = [prose("Berths beside the words."), prose("A blue pier"), prose("Last line.")];
    assert_eq!(rich(&format!("Berths {picture}beside the words.\\par Last line.\\par"))?, expected);
    Ok(())
}

#[test]
fn a_floating_shape_gives_its_description_and_its_own_text() -> Tested<()> {
    let sign = shaped(&[told("wzDescription", "A warning sign"), "{\\shptxt Mind the gap\\par}".to_owned()].concat());
    assert_eq!(
        rich(&format!("Berths.{sign}\\par"))?,
        [prose("Berths."), prose("A warning sign"), prose("Mind the gap")]
    );
    Ok(())
}

#[test]
fn an_embedded_object_gives_the_description_of_its_picture_and_not_its_data() -> Tested<()> {
    let picture = pictured(&told("wzDescription", "The list of berths as a file"));
    let object =
        format!("{{\\object\\objemb{{\\*\\objclass Package}}{{\\*\\objdata 0105000002}}{{\\result {{{picture}}}}}}}");
    assert_eq!(rich(&format!("Berths.{object}\\par"))?, [prose("Berths."), prose("The list of berths as a file")]);
    Ok(())
}

#[test]
fn a_picture_inside_a_property_gives_neither_its_bytes_nor_a_second_description() -> Tested<()> {
    let inner = format!("{{\\pict{{\\*\\picprop{}}}89504e47}}", told("wzDescription", "inner"));
    let shape = shaped(&[told("pib", &inner), told("wzDescription", "A floating pier")].concat());
    assert_eq!(rich(&format!("{shape}Berths.\\par"))?, [prose("Berths."), prose("A floating pier")]);
    Ok(())
}

#[test]
fn a_picture_without_a_description_or_in_a_header_or_hidden_gives_nothing() -> Tested<()> {
    let described = pictured(&told("wzDescription", "A blue pier"));
    let cases = [
        pictured(&told("wzName", "Picture 1")),
        pictured(&told("wzDescription", " ")),
        pictured("{\\sp{\\sv A blue pier}}"),
        format!("{{\\header {described}}}"),
        format!("{{\\v {described}}}"),
    ];
    for case in cases {
        assert_eq!(rich(&format!("Berths.{case}\\par"))?, [prose("Berths.")], "{case}");
    }
    Ok(())
}

#[test]
fn a_property_name_outside_a_property_is_text() -> Tested<()> {
    assert_eq!(rich("{\\sn wzDescription}{\\sv A pier}\\par")?, [prose("wzDescriptionA pier")]);
    Ok(())
}

#[test]
fn a_wrapped_web_page_gives_no_description_beside_its_own_markup() -> Tested<()> {
    let picture = pictured(&told("wzDescription", "A blue pier"));
    assert_eq!(rich(&format!("\\fromhtml1 <p>Berths.</p>{picture}"))?, [prose("Berths.")]);
    let unread = pictured(&told("wzDescription", "\\'d0\\'65"));
    assert_eq!(rich(&format!("\\ansicpg1361\\fromhtml1 <p>Berths.</p>{unread}"))?, [prose("Berths.")]);
    Ok(())
}

#[test]
fn a_description_in_a_set_that_is_not_read_refuses_the_file_and_another_property_does_not() -> Tested<()> {
    let page = "\\ansicpg1361 ";
    let named = rich(&format!("{page}{}Berths.\\par", pictured(&told("wzName", "\\'d0\\'65"))))?;
    assert_eq!(named, [prose("Berths.")]);
    let refused = rich(&format!("{page}{}Berths.\\par", pictured(&told("wzDescription", "\\'d0\\'65"))));
    let said = refused.err().ok_or("a refusal")?.to_string();
    assert_eq!(said, "holds text in the code page 1361, which is not read");
    Ok(())
}
