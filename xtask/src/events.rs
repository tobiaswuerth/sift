use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::blames::{Blame, Unseen, blame, held, named, news, unseen};
use crate::guard::{Answer, ToolCall, UNREAD, of_the_main_session};
use crate::guard_folder::GuardFolder;
use crate::looks::{Ended, Looks};
use crate::notes::Caller;
use crate::turns::Clock;

pub const AFTER: &[&str] = &["PostToolUse", "PostToolUseFailure"];
pub const CHANGED_FILES: &str = "changed while this call ran, and a sub-agent does not change the gate's files: stop, say so \
                           in your report, and leave the files as they are, since the reviewer restores them; your \
                           further calls that write or run are refused";
pub const HOLDING: &str = "changed while an earlier call of yours ran, so the calls of this agent that write or run are \
                           refused: read what you still need, and end with a report that says so";
pub const NEWS: &str = "a sub-agent's call changed files of the gate, or the guard could not tell whether it did: \
                        look at the files, and restore them or keep them";
pub const UNLOOKED: &str = "the guard could not look at the gate's files before this call, so it refuses it";
pub const UNLOOKED_AFTER: &str = "the guard could not look at the gate's files after this call, so nobody knows whether \
                                  it changed one: stop and say so in your report";
pub const UNNOTED: &str = "the guard could not note what this call of the reviewer changes, so a sub-agent that works \
                           beside it may be blamed for it";
pub const UNTOLD_REVIEWER: &str = "and the guard could not note it for the reviewer either";

const TOO_SLOW: &str = "it took too long";

pub struct Station<'a> {
    pub root: &'a Path,
    pub temp: PathBuf,
    pub clock: &'a dyn Clock,
}

fn context(event: &str, text: &str) -> Answer {
    Answer::Told(json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}}).to_string())
}

fn after(call: &ToolCall) -> bool {
    AFTER.contains(&call.event.as_str())
}

fn reviewed(call: &ToolCall, looks: &Looks<'_>) -> io::Result<Answer> {
    let id = call.id.as_deref().filter(|_| call.writes());
    if !after(call) {
        return id.map_or(Ok(()), |id| looks.begin(Caller::Reviewer, id)).map(|()| Answer::Passed);
    }
    let (files, stand) = (call.files(&looks.grounds()), call.stand.as_deref().unwrap_or_default());
    id.map_or(Ok(()), |id| looks.end_of_reviewer(&Ended { id, stand, files: files.as_deref() }))?;
    let news = news(looks.folder, looks.clock)?;
    Ok(if news.is_empty() { Answer::Passed } else { context(&call.event, &format!("{NEWS}: {}", news.join("; "))) })
}

fn begun(call: &ToolCall, looks: &Looks<'_>) -> io::Result<Answer> {
    if !call.writes() {
        return Ok(Answer::Passed);
    }
    if let Some(places) = held(looks.folder, &call.agent)? {
        return Ok(Answer::Refused(format!("{} {HOLDING}", named(&places))));
    }
    if let Some(refused) = call.refused(&looks.grounds()) {
        return Ok(Answer::Refused(refused));
    }
    let Some(id) = &call.id else { return Ok(Answer::Refused(UNREAD.to_owned())) };
    looks.begin(Caller::Agent, id).map(|()| Answer::Passed)
}

fn ended(call: &ToolCall, looks: &Looks<'_>) -> io::Result<Answer> {
    let Some(id) = call.id.as_ref().filter(|_| call.writes()) else { return Ok(Answer::Passed) };
    let places = looks.end_of_agent(id, call.stand.as_deref().unwrap_or_default())?;
    if places.is_empty() {
        return Ok(Answer::Passed);
    }
    blame(looks.folder, looks.clock, &Blame { agent: &call.agent, places: &places })?;
    Ok(Answer::Refused(format!("{} {CHANGED_FILES}", named(&places))))
}

fn judged(station: &Station<'_>, call: &ToolCall, caller: Caller) -> io::Result<Answer> {
    let folder = GuardFolder::of(station.root)?;
    let looks = Looks { root: station.root, temp: station.temp.clone(), folder: &folder, clock: station.clock };
    match (caller, after(call)) {
        (Caller::Reviewer, _) => reviewed(call, &looks),
        (Caller::Agent, false) => begun(call, &looks),
        (Caller::Agent, true) => ended(call, &looks),
    }
}

fn untaken(call: &ToolCall, caller: Caller, why: &str) -> Answer {
    match (caller, after(call)) {
        (Caller::Reviewer, _) => context(&call.event, &format!("{UNNOTED}: {why}")),
        (Caller::Agent, false) => Answer::Refused(format!("{UNLOOKED}: {why}")),
        (Caller::Agent, true) => Answer::Refused(format!("{UNLOOKED_AFTER}: {why}")),
    }
}

fn missed(station: &Station<'_>, call: &ToolCall, caller: Caller, why: &str) -> Answer {
    let id = call.id.as_deref().filter(|_| caller == Caller::Agent && after(call) && call.writes());
    let noted = id.map_or(Ok(()), |id| {
        GuardFolder::of(station.root).and_then(|folder| unseen(&folder, &Unseen { agent: &call.agent, id, why }))
    });
    match noted {
        Ok(()) => untaken(call, caller, why),
        Err(error) => untaken(call, caller, &format!("{why}, {UNTOLD_REVIEWER}: {error}")),
    }
}

fn caller(call: &str) -> Caller {
    if of_the_main_session(call) { Caller::Reviewer } else { Caller::Agent }
}

#[must_use]
pub fn answer(station: &Station<'_>, said: &str) -> Answer {
    let caller = caller(said);
    match (ToolCall::read(said), caller) {
        (None, Caller::Reviewer) => Answer::Passed,
        (None, Caller::Agent) => Answer::Refused(UNREAD.to_owned()),
        (Some(call), Caller::Reviewer) if !call.writes() && !after(&call) => Answer::Passed,
        (Some(call), _) => {
            judged(station, &call, caller).unwrap_or_else(|error| missed(station, &call, caller, &error.to_string()))
        }
    }
}

#[must_use]
pub fn silence(station: &Station<'_>, said: &str) -> Answer {
    let untold = || Answer::Refused(UNREAD.to_owned());
    ToolCall::read(said).map_or_else(untold, |call| missed(station, &call, caller(said), TOO_SLOW))
}
