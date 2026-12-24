use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::num::{at, wide};
use sift_core::query::Query;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::{Answer, Form, Hit, LATE, Request, total};
use crate::around::focused;
use crate::asked::{Asked, Pinned, Tardy};
use crate::fields::chosen;
use crate::spans::{Focus, Matched, Turned};

const MOST_COPIES: usize = 10;
const UNCUT_REACH: usize = 500;

struct Pointed<'a> {
    at: String,
    copies: Vec<String>,
    held: &'a Pinned,
}

#[derive(Default)]
struct Glimpse {
    text: String,
    focus: Range<usize>,
    under: String,
    fields: Vec<FieldValue>,
}

pub(crate) struct Assembling<'a> {
    pub(crate) asked: &'a Asked<'a>,
    pub(crate) queries: &'a [Arc<Query>],
    pub(crate) request: &'a Request,
}

impl Assembling<'_> {
    fn sought(&self, phrasings: &[u32]) -> BTreeSet<&str> {
        let queries = phrasings.iter().filter_map(|phrasing| self.queries.get(at(*phrasing)));
        queries.flat_map(|query| &query.wanted).map(String::as_str).collect()
    }
}

pub(crate) fn filled(filling: &Assembling<'_>, order: &[Turned<'_>], size: usize) -> Answer {
    let asked = filling.asked;
    let mut answer = Answer::default();
    let mut budget = size;
    let least = asked.held.iter().map(|held| held.name.len().saturating_add(6)).min().unwrap_or(usize::MAX);
    for (number, turned) in order.iter().enumerate() {
        if budget < least {
            answer.more = answer.more.saturating_add(wide(order.len().saturating_sub(number)));
            break;
        }
        let HitPlace { hit, form, late } = placing(filling, turned, budget);
        if late {
            answer.partial = Some(LATE.to_owned());
        }
        if let Some(hit) = hit {
            answer.place(&mut budget, hit, form);
        }
    }
    answer
}

struct HitPlace {
    hit: Option<Hit>,
    form: Form,
    late: bool,
}

fn placing(filling: &Assembling<'_>, turned: &Turned<'_>, budget: usize) -> HitPlace {
    let Assembling { asked, request, .. } = *filling;
    let form = if request.compact { Form::Bare } else { Form::Whole };
    let scope = turned.span.scope;
    let place = match asked.readable(scope, pointer(asked, turned)) {
        Ok(Some(Some(place))) => place,
        Ok(None | Some(None)) => return HitPlace { hit: None, form, late: false },
        Err(Tardy) => return HitPlace { hit: None, form, late: true },
    };
    let roomy = budget > place.at.len() && !asked.late();
    let reading = if roomy { form } else { Form::Bare };
    let read = asked.readable(scope, glimpse(asked, turned, &place, reading, &request.fields));
    let timely = read.and_then(|glimpse| if asked.late() { Err(Tardy) } else { Ok(glimpse) });
    match timely {
        Ok(Some(glimpse)) => HitPlace { hit: Some(shown(filling, turned, place, glimpse, budget)), form, late: false },
        unread => {
            let pointed = shown(filling, turned, place, Glimpse::default(), budget);
            HitPlace { hit: Some(pointed), form: Form::Whole, late: unread.is_err() }
        }
    }
}

fn glimpse(
    asked: &Asked<'_>,
    turned: &Turned<'_>,
    place: &Pointed<'_>,
    reading: Form,
    names: &[String],
) -> Result<Glimpse, Failure> {
    let span = &turned.span;
    let texts = &span.part.opened.texts;
    let io = place.held.io(asked.deadline);
    let lines = if reading == Form::Whole {
        texts.lines(io, span.content, span.first_line, span.last_line)?
    } else {
        Vec::new()
    };
    let headings = texts.under(io, span.content, span.first_line)?;
    Ok(Glimpse {
        focus: best_passage(span, &lines),
        text: lines.join("\n"),
        under: headed_under(span.first_place.as_ref(), &headings),
        fields: shown_fields(span, io, names)?,
    })
}

fn best_passage(span: &Matched<'_>, lines: &[String]) -> Range<usize> {
    let offset = |number: u32, within: u32| {
        let before = lines.iter().take(at(number.saturating_sub(span.first_line)));
        total(before.map(|line| line.len().saturating_add(1))).saturating_add(at(within))
    };
    let Focus { first_line, from, last_line, to } = span.focus;
    offset(first_line, from)..offset(last_line, to)
}

fn shown(filling: &Assembling<'_>, turned: &Turned<'_>, place: Pointed<'_>, glimpse: Glimpse, budget: usize) -> Hit {
    let mut hit = Hit {
        at: place.at,
        under: glimpse.under,
        text: glimpse.text,
        copies: place.copies,
        phrasings: turned.phrasings.clone(),
        fields: glimpse.fields,
        marked: turned.span.marked,
        cut: false,
        focus: None,
    };
    let long = hit.cost() > budget;
    let room = hit.room(budget);
    let reach = if long { room.div_euclid(2) } else { UNCUT_REACH };
    let sought = filling.sought(&hit.phrasings);
    hit.focus = (!hit.text.is_empty()).then(|| focused(&hit.text, &glimpse.focus, &sought, reach));
    if long {
        hit.begin_at(glimpse.focus.start.min(hit.text.len().saturating_sub(room)));
    }
    hit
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
    let io = held.io(asked.deadline);
    let Some(content) = span.part.opened.texts.content(io, span.content)? else { return Ok(None) };
    let paths = held.snapshot.catalog().holders(io, &content.hash, MOST_COPIES.saturating_add(1))?;
    let Some((first, copies)) = paths.split_first() else { return Ok(None) };
    let name = &held.name;
    let at = format!("{name}/{first}:{}-{}", span.first_line, span.last_line);
    Ok(Some(Pointed { at, copies: copies.iter().map(|path| format!("{name}/{path}")).collect(), held }))
}
