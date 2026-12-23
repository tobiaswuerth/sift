const MOST_SHEET_NAME: usize = 200;
const CUT_MARK: char = '…';

pub(crate) fn sheet_name(written: &str) -> String {
    let held = written.get(..written.floor_char_boundary(MOST_SHEET_NAME)).unwrap_or(written);
    if held.len() < written.len() { format!("{held}{CUT_MARK}") } else { written.to_owned() }
}
