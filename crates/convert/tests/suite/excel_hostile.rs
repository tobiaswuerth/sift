use sift_proto::block::fits;
use sift_testkit::seeded::Seeded;

use crate::excel::{book, packaged, shown};
use crate::office::{Tested, convert};

const ROUNDS: usize = 300;

fn mutated(random: &mut Seeded, base: &[u8]) -> Vec<u8> {
    let mut bytes = base.to_vec();
    if bytes.is_empty() {
        return bytes;
    }
    let position = usize::try_from(random.below(u64::try_from(bytes.len()).unwrap_or(1))).unwrap_or(0);
    let change = u8::try_from(random.below(255)).unwrap_or(0);
    if let Some(byte) = bytes.get_mut(position) {
        *byte ^= change;
    }
    bytes
}

#[test]
fn hostile_excel_archives_are_read_or_refused() -> Tested<()> {
    let valid = book(&[shown(
        "Sheet",
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>amber</t></is></c></row></sheetData>",
    )])?;
    let mut random = Seeded::new(0x6d36_0218);
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let bytes = match round.checked_rem(3) {
            Some(0) => mutated(&mut random, &valid),
            Some(1) => {
                let length = usize::try_from(random.below(128)).unwrap_or(0);
                random.bytes(length)
            }
            _ => {
                let mut cut = valid.clone();
                let length = usize::try_from(random.below(u64::try_from(cut.len()).unwrap_or(1))).unwrap_or(0);
                cut.truncate(length);
                cut
            }
        };
        let sound = match convert("hostile.xlsx", bytes) {
            Ok(blocks) => fits(&blocks),
            Err(reason) => !reason.to_string().is_empty(),
        };
        if !sound {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<usize>::new());
    Ok(())
}

#[test]
fn excel_sheet_entities_are_refused() -> Tested<()> {
    let workbook = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sheet\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>";
    let sheet = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>&secret;</t></is></c></row></sheetData></worksheet>";
    let bytes =
        packaged(workbook).with("xl/_rels/workbook.xml.rels", rels).with("xl/worksheets/sheet1.xml", sheet).zipped()?;
    let refusal = convert("entity.xlsx", bytes).err().ok_or("a refusal")?;
    assert!(refusal.to_string().contains("entity"), "{refusal}");
    Ok(())
}
