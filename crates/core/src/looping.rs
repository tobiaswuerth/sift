const LOOKED_AT: usize = 8 << 10;
const LEAST_COPIES: usize = 4;
const LEAST_LETTERS: usize = 4 << 10;
const LEAST_LINES: usize = 100;

#[must_use]
pub fn unlooped(text: &str) -> Option<&str> {
    let tail: Vec<char> = text.chars().rev().take(LOOKED_AT).collect();
    let copy = repeated(&tail)?;
    let before = text.chars().rev().skip(copy);
    let again = before.zip(text.chars().rev()).take_while(|(one, other)| one == other).count();
    let (copied, _) = text.char_indices().rev().take(again).last()?;
    let (kept, further) = text.split_at_checked(copied)?;
    let line = further.find('\n').filter(|_| !kept.ends_with('\n'));
    text.get(..line.map_or(copied, |line| copied.saturating_add(line).saturating_add(1)))
}

fn repeated(tail: &[char]) -> Option<usize> {
    let (mut borders, mut lines) = (Vec::<usize>::with_capacity(tail.len()), 0_usize);
    for (length, letter) in (1_usize..).zip(tail) {
        let mut border = borders.last().copied().unwrap_or_default();
        while border > 0 && tail.get(border) != Some(letter) {
            border = border.checked_sub(1).and_then(|before| borders.get(before)).copied().unwrap_or_default();
        }
        if length > 1 && tail.get(border) == Some(letter) {
            border = border.saturating_add(1);
        }
        borders.push(border);
        lines = lines.saturating_add(usize::from(*letter == '\n'));
        let copy = length.saturating_sub(border);
        let beyond_a_page = length >= LEAST_LETTERS || lines >= LEAST_LINES;
        if beyond_a_page && copy.saturating_mul(LEAST_COPIES) <= length {
            return Some(copy);
        }
    }
    None
}
