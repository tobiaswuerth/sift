use crate::office::{Tested, convert, word};

fn form(data: &str, code: &str) -> String {
    format!(
        "<w:r><w:fldChar w:fldCharType=\"begin\"><w:ffData><w:name w:val=\"Berth\"/><w:enabled/>{data}</w:ffData></w:fldChar></w:r>\
         <w:r><w:instrText xml:space=\"preserve\"> {code} </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>"
    )
}

fn said(field: &str) -> Tested<Vec<String>> {
    let body = format!("<w:p><w:r><w:t xml:space=\"preserve\">Berth: </w:t></w:r>{field}<w:r><w:t>.</w:t></w:r></w:p>");
    Ok(convert("form.docx", word(&body)?)?.into_iter().map(|piece| piece.text).collect())
}

#[test]
fn a_box_of_an_older_form_shows_whether_it_is_ticked() -> Tested<()> {
    let cases = [
        ("<w:default w:val=\"0\"/><w:checked/>", "☒"),
        ("<w:default w:val=\"0\"/><w:checked w:val=\"1\"/>", "☒"),
        ("<w:default w:val=\"1\"/><w:checked w:val=\"0\"/>", "☐"),
        ("<w:default w:val=\"1\"/>", "☒"),
        ("<w:default w:val=\"0\"/>", "☐"),
        ("<w:sizeAuto/>", "☐"),
    ];
    for (held, shown) in cases {
        let field = form(&format!("<w:checkBox>{held}</w:checkBox>"), "FORMCHECKBOX");
        assert_eq!(said(&field)?, [format!("Berth: {shown}.")], "{held}");
    }
    Ok(())
}

#[test]
fn a_drop_down_of_an_older_form_shows_the_entry_that_is_chosen() -> Tested<()> {
    let entries = "<w:listEntry w:val=\"Quay\"/><w:listEntry w:val=\"Pier\"/><w:listEntry w:val=\"Slip\"/>";
    let cases = [
        ("<w:result w:val=\"1\"/>", "Pier"),
        ("<w:result w:val=\"0\"/><w:default w:val=\"2\"/>", "Quay"),
        ("<w:default w:val=\"2\"/>", "Slip"),
        ("", "Quay"),
        ("<w:result w:val=\"9\"/>", ""),
        ("<w:result w:val=\"none\"/>", "Quay"),
    ];
    for (held, shown) in cases {
        let field = form(&format!("<w:ddList>{held}{entries}</w:ddList>"), "FORMDROPDOWN");
        assert_eq!(said(&field)?, [format!("Berth: {shown}.")], "{held}");
    }
    assert_eq!(said(&form("<w:ddList/>", "FORMDROPDOWN"))?, ["Berth: ."]);
    let many = |chosen: usize| {
        let quays = "<w:listEntry w:val=\"Quay\"/>".repeat((1 << 10) + 1);
        said(&form(&format!("<w:ddList><w:result w:val=\"{chosen}\"/>{quays}</w:ddList>"), "FORMDROPDOWN"))
    };
    assert_eq!((many((1 << 10) - 1)?, many(1 << 10)?), (vec!["Berth: Quay.".to_owned()], vec!["Berth: .".to_owned()]));
    Ok(())
}

#[test]
fn a_form_field_in_a_hidden_run_shows_nothing() -> Tested<()> {
    let field = form("<w:checkBox><w:checked/></w:checkBox>", "FORMCHECKBOX");
    let hidden = field.replacen("<w:r>", "<w:r><w:rPr><w:vanish/></w:rPr>", 1);
    assert_eq!(said(&hidden)?, ["Berth: ."]);
    Ok(())
}
