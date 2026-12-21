use sift_core::fields::FieldValue;
use sift_core::num::{at, wide};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::{Answer, Form, Hit, LATE, Request};
use crate::fields::chosen;
use crate::gather::{Asked, Pinned};
use crate::late::timely;
use crate::spans::{Matched, Turned};

const MOST_COPIES: usize = 10;

struct Pointed<'a> {
    at: String,
    copies: Vec<String>,
    held: &'a Pinned,
}

struct Glimpse {
    hit: Hit,
    whole: bool,
}

pub(crate) fn filled(
    asked: &Asked<'_>,
    order: &[Turned<'_>],
    size: usize,
    request: &Request,
) -> Result<Answer, Failure> {
    let mut answer = Answer::default();
    let (mut budget, form) = (size, if request.compact { Form::Bare } else { Form::Whole });
    let least = asked.held.iter().map(|held| held.name.len().saturating_add(6)).min().unwrap_or(usize::MAX);
    for (number, turned) in order.iter().enumerate() {
        if budget < least {
            answer.more = answer.more.saturating_add(wide(order.len().saturating_sub(number)));
            break;
        }
        let pointed = timely(pointer(asked, turned))?;
        let Some(place) = pointed.value else {
            answer.partial = answer.partial.or_else(|| (!pointed.whole).then(|| LATE.to_owned()));
            continue;
        };
        let roomy = budget > place.at.len() && !asked.late();
        let reading = if roomy && form == Form::Whole { Form::Whole } else { Form::Bare };
        let glimpse = glimpse(asked, turned, place, reading, &request.fields)?;
        if glimpse.whole {
            answer.place(&mut budget, glimpse.hit, form);
        } else {
            answer.partial = Some(LATE.to_owned());
            answer.place(&mut budget, Hit { text: String::new(), ..glimpse.hit }, Form::Whole);
        }
    }
    Ok(answer)
}

fn glimpse(
    asked: &Asked<'_>,
    turned: &Turned<'_>,
    place: Pointed<'_>,
    reading: Form,
    names: &[String],
) -> Result<Glimpse, Failure> {
    let span = &turned.span;
    let texts = &span.part.opened.texts;
    let io = place.held.collection.io(asked.deadline);
    let lines = if reading == Form::Whole {
        texts.lines(io, span.content, span.first_line, span.last_line)
    } else {
        Ok(Vec::new())
    };
    let (read, headed) = (timely(lines)?, timely(texts.under(io, span.content, span.first_line))?);
    let listed = timely(shown_fields(span, io, names))?;
    let whole = !asked.late() && read.whole && headed.whole && listed.whole;
    let (text, under) = (read.value.join("\n"), headed_under(span.first_place.as_ref(), &headed.value));
    let hit = Hit {
        at: place.at,
        under,
        text,
        copies: place.copies,
        phrasings: turned.phrasings.clone(),
        fields: listed.value,
        marked: span.marked,
        cut: false,
    };
    Ok(Glimpse { hit, whole })
}

fn headed_under(place: Option<&sift_core::place::Place>, headings: &[String]) -> String {
    let label = place.map(sift_core::place::Place::label);
    let headings = headings.join(" > ");
    match (label, headings.is_empty()) {
        (Some(label), true) => label,
        (Some(label), false) => format!("{label} > {headings}"),
        (None, _) => headings,
    }
}

fn shown_fields(span: &Matched<'_>, io: Io<'_>, names: &[String]) -> Result<Vec<FieldValue>, Failure> {
    let texts = &span.part.opened.texts;
    let content = if names.is_empty() { None } else { texts.content(io, span.content)? };
    Ok(content.map(|content| texts.fields(io, &content)).transpose()?.map_or_else(Vec::new, |held| chosen(held, names)))
}

fn pointer<'a>(asked: &'a Asked<'_>, turned: &Turned<'_>) -> Result<Option<Pointed<'a>>, Failure> {
    asked.survey.note_pointer();
    let span = &turned.span;
    let Some(held) = asked.held.get(at(span.scope)) else { return Ok(None) };
    let io = held.collection.io(asked.deadline);
    let Some(content) = span.part.opened.texts.content(io, span.content)? else { return Ok(None) };
    let paths = held.snapshot.catalog().holders(io, &content.hash, MOST_COPIES.saturating_add(1))?;
    let Some((first, copies)) = paths.split_first() else { return Ok(None) };
    let name = &held.name;
    let at = format!("{name}/{first}:{}-{}", span.first_line, span.last_line);
    Ok(Some(Pointed { at, copies: copies.iter().map(|path| format!("{name}/{path}")).collect(), held }))
}
