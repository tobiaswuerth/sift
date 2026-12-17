use sift_core::num::at;
use sift_core::time::Deadline;
use sift_index::collection::Collection;

use crate::answer::{Lines, Refusal};

pub fn read(collection: &Collection, pointer: &str, size: usize, deadline: Deadline) -> Result<Lines, Refusal> {
    let (path, first, last) = pointed(pointer).ok_or_else(|| Refusal::Pointer(pointer.to_owned()))?;
    let snapshot = collection.snapshot();
    let entry = snapshot.position(path).and_then(|place| snapshot.catalog().get(place));
    let content = entry.and_then(|entry| entry.state.content());
    let placed = content.and_then(|content| snapshot.place(content));
    let located = placed.and_then(|(part, number)| Some((snapshot.parts().get(at(part))?, number)));
    let (part, number) = located.ok_or_else(|| Refusal::Unknown(path.to_owned()))?;
    let texts = &part.opened.texts;
    let last = last.min(texts.length(number));
    let lines = texts.lines(collection.io(deadline), number, first, last)?;
    let mut taken = 0_usize;
    let mut kept = 0_u32;
    for line in &lines {
        if kept > 0 && taken + line.len() >= size {
            break;
        }
        taken += line.len() + 1;
        kept += 1;
    }
    let end = first + kept.checked_sub(1).ok_or_else(|| Refusal::Pointer(pointer.to_owned()))?;
    let text = lines.get(..at(kept)).unwrap_or_default().join("\n");
    let rest = (end < last).then(|| format!("{path}:{}-{last}", end + 1));
    Ok(Lines { at: format!("{path}:{first}-{end}"), text, rest })
}

fn pointed(pointer: &str) -> Option<(&str, u32, u32)> {
    let ranged = pointer.rsplit_once(':').and_then(|(path, lines)| {
        let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
        Some((path, first.parse::<u32>().ok()?, last.parse::<u32>().ok()?))
    });
    let (path, first, last) = ranged.unwrap_or((pointer, 1, u32::MAX));
    (first >= 1 && first <= last).then_some((path, first, last))
}
