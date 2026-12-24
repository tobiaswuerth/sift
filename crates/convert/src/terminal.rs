use std::borrow::Cow;
use std::ops::RangeInclusive;

const CONTROL_BEGINS: char = '\u{1b}';
const BELL: char = '\u{7}';
const PARAMETERS: RangeInclusive<char> = ' '..='?';
const FINALS: RangeInclusive<char> = '@'..='~';

pub(crate) fn uncoloured(text: &str) -> Cow<'_, str> {
    let Some((before, rest)) = text.split_once(CONTROL_BEGINS) else { return Cow::Borrowed(text) };
    let mut plain = before.to_owned();
    rest.split(CONTROL_BEGINS).for_each(|part| plain.push_str(after_control(part)));
    Cow::Owned(plain)
}

fn after_control(part: &str) -> &str {
    let mut letters = part.chars();
    match letters.next() {
        Some('[') => {
            let rest = letters.as_str().trim_start_matches(|letter| PARAMETERS.contains(&letter));
            rest.strip_prefix(|letter| FINALS.contains(&letter)).unwrap_or(rest)
        }
        Some(']') => {
            let ended = part.find([BELL, '\n']).and_then(|at| part.get(at..));
            ended.unwrap_or_default().trim_start_matches(BELL)
        }
        Some('(' | ')') => {
            letters.next();
            letters.as_str()
        }
        _ => letters.as_str(),
    }
}

pub(crate) fn last_written(text: &str) -> String {
    let kept = |line: &str| line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default().to_owned();
    text.split('\n').map(kept).collect::<Vec<String>>().join("\n")
}
