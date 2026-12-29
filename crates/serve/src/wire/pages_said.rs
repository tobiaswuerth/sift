use sift_engine::page_reply::{PagesReading, PagesTold};
use sift_engine::wording::first_of;
use sift_sync::{FilesLeft, HeldBack, NamedFiles, WithoutRoom};

const TAKEN_UP: &str = "a reading that was under way was called back and goes on with this sync";

fn counted(count: u64, one: &str, several: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {several}") }
}

fn listed(count: u64, names: impl Iterator<Item = String>) -> String {
    let names: Vec<String> = names.collect();
    if names.is_empty() { String::new() } else { format!(": {}", first_of(&names, count)) }
}

fn held(told: &PagesTold) -> Option<String> {
    let HeldBack { documents, pages_left } = told.held;
    if documents == 0 {
        return None;
    }
    let several = documents > 1;
    let (own, them) = if several { ("their", "them") } else { ("its", "it") };
    let pages = match pages_left {
        left if told.at_most => format!("{own} pages are read, at most {left}"),
        1 => format!("{own} last page is read"),
        left => format!("{own} {left} pages are read"),
    };
    let held = counted(documents, "document is", "documents are");
    if pages_left == 0 {
        let syncs = matches!(told.reading, PagesReading::Underway { .. } | PagesReading::Waiting(_));
        let enters = if syncs { "the sync under way" } else { "`sift sync`" };
        return Some(format!("{held} held and read whole: {enters} lets {them} in"));
    }
    let further = match &told.reading {
        PagesReading::Idle => format!("`sift sync` goes on with {them}"),
        PagesReading::Unset => format!("no reading model is set, and `sift sync` lets {them} in without"),
        PagesReading::Underway { .. }
        | PagesReading::Waiting(_)
        | PagesReading::Recalled(_)
        | PagesReading::Ended(_) => underway(&told.reading),
    };
    Some(format!("{held} held until {pages}; {further}"))
}

fn underway(reading: &PagesReading) -> String {
    match reading {
        PagesReading::Underway { pictures_wait: Some(why), .. } => {
            format!("the reading goes on in the engine, but its pictures wait for the describing model: {why}")
        }
        PagesReading::Idle | PagesReading::Unset | PagesReading::Underway { pictures_wait: None, .. } => {
            "the reading goes on in the engine".to_owned()
        }
        PagesReading::Waiting(why) => format!("the reading waits: {why}"),
        PagesReading::Recalled(why) => format!("the reading was called back: {why}"),
        PagesReading::Ended(why) => format!("the reading ended: {why}"),
    }
}

fn owed(told: &PagesTold) -> Option<String> {
    if told.owed.pages == 0 || told.held.documents > 0 {
        return None;
    }
    let further = match &told.reading {
        PagesReading::Unset => ", as no reading model is set: `sift reader FOLDER` sets one".to_owned(),
        PagesReading::Idle => " yet: `sift sync` reads on".to_owned(),
        PagesReading::Underway { .. }
        | PagesReading::Waiting(_)
        | PagesReading::Recalled(_)
        | PagesReading::Ended(_) => format!(" yet; {}", underway(&told.reading)),
    };
    let of = counted(told.owed.documents, "document", "documents");
    let pages = counted(told.owed.pages, &format!("page of {of} is"), &format!("pages of {of} are"));
    Some(format!("{pages} not read{further}"))
}

fn without_room(short: &WithoutRoom) -> String {
    let files = counted(short.count, "file waits", "files wait");
    let needing = short.named.iter().map(|file| format!("`{}` needs {}", file.path, bytes(file.needed)));
    let free = if short.named.is_empty() { String::new() } else { format!("; {} free", are(short.free)) };
    format!("{files} for space on the disk of the store{}{free}", listed(short.count, needing))
}

fn bytes(count: u64) -> String {
    counted(count, "byte", "bytes")
}

fn are(count: u64) -> String {
    counted(count, "byte is", "bytes are")
}

fn left(files: &FilesLeft) -> String {
    let named = files.named.iter().map(|file| format!("`{}` ({})", file.path, file.reason));
    let left = counted(files.count, "file is", "files are");
    format!("{left} left for the next sync{}", listed(files.count, named))
}

fn lost(files: &NamedFiles) -> String {
    let named = files.named.iter().map(|file| format!("`{file}`"));
    let lost = counted(files.count, "file", "files");
    format!("what was read of {lost} was lost and is read again{}", listed(files.count, named))
}

pub(crate) fn pages_said(told: &PagesTold) -> Vec<String> {
    let taken_up = told.taken_up.then(|| TAKEN_UP.to_owned());
    let left = (told.left.count > 0).then(|| left(&told.left));
    let lost = (told.lost_readings.count > 0).then(|| lost(&told.lost_readings));
    let short = told.without_room.as_ref().map(without_room);
    [taken_up, held(told), owed(told), short, left, lost].into_iter().flatten().collect()
}
