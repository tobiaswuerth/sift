use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use sift_testkit::golden::assert_golden;

use crate::excel::{attr, book_with, formats_xml, shown};
use crate::office::{Tested, convert};

const FORMATS: [&str; 65] = [
    "General",
    "0",
    "0.00",
    "#,##0",
    "#,##0.00",
    "0%",
    "0.00%",
    "0.00E+00",
    "##0.0E+0",
    "0.0E+0",
    "#.##E-0",
    "# ?/?",
    "# ??/??",
    "# ?/8",
    "?/?",
    "0.0,",
    "0.0,,",
    "#,##0.00_);(#,##0.00)",
    "#,##0.00;[Red]-#,##0.00",
    "[>=1000]0.0,\"k\";0",
    "[<0]\"neg\";[=0]\"zero\";\"pos\"",
    "000-00",
    "\"x\"0",
    "0\" units\"",
    "0.0??",
    "#.#",
    "??0.0",
    "0;-0;\"nil\"",
    "0.00;;",
    "#,##0,",
    "$#,##0.00",
    "[$EUR-407] #,##0.00",
    "0.000",
    "#",
    "00000",
    "yyyy-mm-dd",
    "dd/mm/yyyy hh:mm",
    "h:mm AM/PM",
    "hh:mm:ss",
    "[h]:mm:ss",
    "[mm]:ss",
    "mm:ss.0",
    "mm:ss.00",
    "d-mmm-yy",
    "[$-409]mmm",
    "[$-409]mmmm",
    "[$-409]ddd",
    "[$-409]dddd",
    "[$-409]mmmmm",
    "yy",
    "yyyy",
    "m/d/yy h:mm",
    "h",
    "hh AM/PM",
    "d",
    "dd",
    "[$-409]dddd dd",
    "h:mm:ss a/p",
    "yyyy\\-mm\\-dd\\Thh:mm",
    "m",
    "mm",
    "s",
    "ss",
    "@",
    "0.0 \"a\";@",
];
const VALUES: [&str; 27] = [
    "0",
    "1",
    "-1",
    "0.5",
    "-0.5",
    "1234.5678",
    "-1234.5678",
    "1234567.891",
    "0.000012345",
    "12345",
    "45000.5",
    "2",
    "60",
    "61",
    "1.5",
    "0.1234",
    "1e15",
    "123456789012",
    "0.999",
    "999.995",
    "0.33333333333",
    "2.5",
    "44927.75",
    "0.000011574",
    "1e-10",
    "9.995",
    "-0.004",
];
const SIGNED_FORMATS: [&str; 36] = [
    "[<0]0.0;0.00",
    "[<=0]0.0;0.00",
    "[>0]0.0;0.00",
    "[>=0]0.0;0.00",
    "[>5]0.0;0.00",
    "[<-5]0.0;0.00",
    "[<5]0.0;0.00",
    "[>5]0.0;[<-5]0.00;0.000",
    "[>0]0.0;[<0]0.00;0.000",
    "[<0]0.0;[>0]0.00;0.000",
    "[=0]\"z\";0.0",
    "[<>0]0.0;\"z\"",
    "0.0;0.00;0.000",
    "0.0;0.00",
    "[>=1000]0.0,\"k\";[<=-1000]0.0,\"k\";0",
    "[Red]0.0;[Blue]0.00",
    "[<0]\"n\"General;General",
    "0.0",
    "0.0;",
    "0.0;;",
    ";0.0",
    "0;-0;",
    "0%;0.0%",
    "[>=0]0%;0.0%",
    "[<=5]0.0;[<=10]0.00;0.000",
    "[>-5]0.0;0.00",
    "[<0]0.0",
    "[>0]0.0",
    "[=1]0.0",
    "[<0]0.0;[<0]0.00;0.000",
    "0.0E+0;0.00E+0",
    "# ?/?;# ??/??",
    "[<0]# ?/?;# ??/??",
    "0.0_);(0.0)",
    "0.0;(0.0);\"zero\"",
    "0.0;[Red]0.0",
];
const SIGNED_VALUES: [&str; 11] = ["-10", "-5", "-1", "-0.004", "0", "0.004", "1", "5", "10", "-1234.5", "1234.5"];
const FRACTION_FORMATS: [&str; 15] = [
    "# ?/16",
    "# ?/10",
    "# ?/100",
    "# ??/100",
    "# ?/2",
    "# ?/4",
    "?/16",
    "0 ?/?",
    "General \"x\"",
    "yyyy,",
    "0.0;@",
    "@",
    "0;;;@",
    "[Red]@",
    "0.00E+00 \"x\"",
];
const FRACTION_VALUES: [&str; 9] = ["0", "0.5", "5", "-5", "44927.75", "0.3333", "1234.5", "0.03", "-0.5"];

fn listed(formats: &[&str], values: &[&str]) -> Tested<String> {
    let pairs =
        formats.iter().enumerate().flat_map(|(style, format)| values.iter().map(move |value| (style, format, value)));
    let mut rows = String::from("<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>key</t></is></c></row>");
    for (number, (style, _, value)) in pairs.clone().enumerate() {
        let row = number.saturating_add(2);
        let cell = format!("<c r=\"B{row}\" s=\"{}\"><v>{}</v></c>", style.saturating_add(1), attr(value));
        write!(
            &mut rows,
            "<row r=\"{row}\"><c r=\"A{row}\" t=\"inlineStr\"><is><t>r{number}</t></is></c>{cell}</row>"
        )?;
    }
    let body = format!("<sheetData>{rows}</sheetData>");
    let bytes = book_with(&[shown("Pairs", &body)], None, Some(&formats_xml(formats)?))?;
    let mut held = BTreeMap::new();
    for block in convert("pairs.xlsx", bytes)? {
        for line in block.text.lines() {
            let cells: Vec<&str> = line.trim_matches('|').split(" | ").map(str::trim).collect();
            held.insert(
                cells.first().copied().unwrap_or_default().to_owned(),
                cells.get(1).copied().unwrap_or_default().to_owned(),
            );
        }
    }
    let mut listed = String::new();
    for (number, (_, format, value)) in pairs.enumerate() {
        let text = held.get(&format!("r{number}")).ok_or("a row of the table")?;
        writeln!(&mut listed, "{format}\t{value}\t{text}")?;
    }
    Ok(listed)
}

#[test]
fn excel_cells_show_what_excel_itself_shows() -> Tested<()> {
    let listed = [
        listed(&FORMATS, &VALUES)?,
        listed(&SIGNED_FORMATS, &SIGNED_VALUES)?,
        listed(&FRACTION_FORMATS, &FRACTION_VALUES)?,
    ]
    .concat();
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "excel-shown.txt", &listed);
    Ok(())
}
