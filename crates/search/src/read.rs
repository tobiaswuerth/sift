use sift_core::num::at;
use sift_core::time::Deadline;

use crate::answer::{Lines, Refusal, Scope};

pub fn read(scopes: &[Scope], pointer: &str, size: usize, deadline: Deadline) -> Result<Lines, Refusal> {
    let (name, path, first, last) = pointed(pointer).ok_or_else(|| Refusal::Pointer(pointer.to_owned()))?;
    let unknown = || Refusal::Unknown(format!("{name}/{path}"));
    let scope = scopes.iter().find(|scope| scope.name == name).ok_or_else(unknown)?;
    let snapshot = scope.collection.snapshot();
    let entry = snapshot.position(path).and_then(|place| snapshot.catalog().get(place));
    let content = entry.and_then(|entry| entry.state.content());
    let placed = content.and_then(|content| snapshot.place(content));
    let located = placed.and_then(|(part, number)| Some((snapshot.parts().get(at(part))?, number)));
    let (part, number) = located.ok_or_else(unknown)?;
    let texts = &part.opened.texts;
    let last = last.min(texts.length(number));
    let lines = texts.lines(scope.collection.io(deadline), number, first, last)?;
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
    let rest = (end < last).then(|| format!("{name}/{path}:{}-{last}", end + 1));
    Ok(Lines { at: format!("{name}/{path}:{first}-{end}"), text, rest })
}

fn pointed(pointer: &str) -> Option<(&str, &str, u32, u32)> {
    let (name, rest) = pointer.split_once('/')?;
    let ranged = rest.rsplit_once(':').and_then(|(path, lines)| {
        let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
        Some((path, first.parse::<u32>().ok()?, last.parse::<u32>().ok()?))
    });
    let (path, first, last) = ranged.unwrap_or((rest, 1, u32::MAX));
    (!name.is_empty() && first >= 1 && first <= last).then_some((name, path, first, last))
}
