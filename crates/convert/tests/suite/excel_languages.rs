use std::collections::BTreeSet;

use crate::excel_formats::line;
use crate::office::Tested;

const THIRD_OF_MARCH: &str = "46084";
const FIRST_OF_JANUARY: u32 = 46_023;
const DAYS_BETWEEN: u32 = 31;

fn told(format: &str, value: &str) -> Tested<String> {
    let line = line(&[format], &[value])?;
    Ok(line.trim_matches(['|', ' ']).to_owned())
}

#[test]
fn excel_a_date_is_written_in_the_language_its_format_names() -> Tested<()> {
    let cases = [
        ("[$-407]d. mmmm yyyy", "3. März 2026"),
        ("[$-407]ddd, d. mmm yy", "Di, 3. Mrz 26"),
        ("[$-807]dddd", "Dienstag"),
        ("[$-10407]mmmm", "März"),
        ("[$-407]mmmmm", "M"),
        ("[$-de-DE]d. mmmm yyyy;@", "3. März 2026"),
        ("[$-DE-ch]mmmm", "März"),
        ("[$-40C]d mmmm yyyy", "3 mars 2026"),
        ("[$-fr-FR]dddd", "mardi"),
        ("[$-410]mmmm", "marzo"),
        ("[$-C0A]dddd, d mmmm", "martes, 3 marzo"),
        ("[$-416]mmmm", "março"),
        ("[$-413]dddd d mmmm", "dinsdag 3 maart"),
        ("[$-41D]dddd", "tisdag"),
        ("[$-406]mmmm", "marts"),
        ("[$-414]dddd", "tirsdag"),
        ("[$-814]dddd", "tysdag"),
        ("[$-nn-NO]dddd", "tysdag"),
        ("[$-40E]mmmm", "március"),
        ("[$-41F]mmmm", "Mart"),
        ("[$-418]mmmm", "martie"),
        ("[$-409]mmmm d, yyyy", "March 3, 2026"),
        ("[$-en-US,1]mmmm", "March"),
        ("[$-F800]dddd, mmmm dd, yyyy", "Tuesday, March 03, 2026"),
        ("[$-x-sysdate]mmmm", "March"),
        ("[$-419]mmmm", "March"),
        ("[$-]mmmm", "March"),
        ("[$-100000407]mmmm", "March"),
        ("[$-407x]mmmm", "March"),
        ("[$-de]mmmm", "März"),
        ("mmmm [$-407]yyyy", "März 2026"),
    ];
    for (format, shown) in cases {
        assert_eq!(told(format, THIRD_OF_MARCH)?, shown, "{format}");
    }
    assert_eq!(told("[$-C07]mmmm mmm", "46023")?, "Jänner Jän");
    assert_eq!(told("[$-de-AT]mmmm", "46023")?, "Jänner");
    assert_eq!(told("[$-10C07]mmmm", "46023")?, "Jänner");
    assert_eq!(told("[$-407]mmmm", "46023")?, "Januar");
    Ok(())
}

#[test]
fn excel_every_language_names_twelve_months_and_seven_days() -> Tested<()> {
    let languages =
        ["409", "407", "C07", "40C", "410", "C0A", "416", "413", "41D", "406", "414", "814", "40E", "41F", "418"];
    for language in languages {
        for (count, form) in [(12, "mmmm"), (12, "mmm"), (7, "dddd"), (7, "ddd")] {
            let format = format!("[$-{language}]{form}");
            let step = if count == 12 { DAYS_BETWEEN } else { 1 };
            let serials = (0..count).map(|at| FIRST_OF_JANUARY.saturating_add(step.saturating_mul(at)).to_string());
            let named = serials.map(|serial| told(&format, &serial)).collect::<Tested<BTreeSet<String>>>()?;
            assert_eq!(named.len(), usize::try_from(count)?, "{format}: {named:?}");
            assert!(named.iter().all(|name| !name.is_empty()), "{format}: {named:?}");
        }
    }
    Ok(())
}

#[test]
fn excel_a_language_changes_nothing_but_the_words_of_a_date() -> Tested<()> {
    let cases = [
        ("[$-407]#,##0.00", "1234.5", "1,234.50"),
        ("[$-407]General", "12.5", "12.5"),
        ("[$-407]# ?/?", "1.5", "1 1/2"),
        ("[$€-407] 0.00", "2", "€ 2.00"),
        ("0;0;[$-407]\"none\"", "0", "none"),
    ];
    for (format, value, shown) in cases {
        assert_eq!(told(format, value)?, shown, "{format}");
    }
    Ok(())
}
