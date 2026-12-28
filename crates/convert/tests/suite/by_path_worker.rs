use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_convert::{
    Allotment, CONVERT_IDLE, ConvertFault, Converter, ConverterKind, Converters, Opener, TurnEnd, Unfolding, finish,
};
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::{Message, Sent};
use sift_proto::readout::Readout;
use sift_proto::stream::receive;
use sift_testkit::clock::Still;
use sift_testkit::converter::read_file;

use crate::{ALLOTTED, PATIENCE, Tested, answer, drain, finished, server};

fn paragraph(text: &str) -> Piece {
    Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }
}

struct Echo {
    ends: bool,
}

impl Converter for Echo {
    fn kind(&self, _name: &str) -> Option<ConverterKind> {
        None
    }

    fn allotment(&self) -> Allotment {
        ALLOTTED
    }

    fn convert(&self, _name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        if self.ends {
            return Err(ConvertFault::Ended("ended".to_owned()));
        }
        finish(unfolding, Readout::whole(vec![paragraph(&unmatched(sent))])).map(|()| TurnEnd::Read)
    }
}

fn unmatched(sent: &Sent) -> String {
    format!("the worker was told {sent:?}")
}

#[test]
fn a_file_is_named_to_the_worker_by_its_path_and_size() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let Some(Message::Convert { call, name, sent, .. }) = receive(from)? else {
                return Err("a convert call".into());
            };
            let expected = Sent::Path { path: "somewhere/deck.pptx".to_owned(), size: 70 << 20 };
            if name != "deck.pptx" || sent != expected {
                return Err(unmatched(&sent).into());
            }
            answer(to, &Message::Readouts { id: call.id, readouts: Readout::whole(vec![paragraph("by path")]) })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let blocks = read_file(&worker, "deck.pptx", Path::new("somewhere/deck.pptx"), 70 << 20)?;
    assert_eq!(blocks, Readout::whole(vec![paragraph("by path")]));
    drop(worker);
    finished(running)
}

#[test]
fn a_file_named_to_the_converters_is_passed_on_and_a_worker_it_ends_is_started_anew() -> Tested {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("note.log");
    fs::write(&path, b"one two")?;
    let starts = Arc::new(AtomicUsize::new(0));
    let opening = Arc::clone(&starts);
    let open: Opener = Arc::new(move || {
        let held: Arc<dyn Converter> = Arc::new(Echo { ends: opening.fetch_add(1, Ordering::SeqCst) == 0 });
        Ok(held)
    });
    let converters = Converters::new(open, Arc::new(Still::default()), CONVERT_IDLE, ALLOTTED);
    let first = read_file(converters.as_ref(), "note.log", &path, 7).err().map(|fault| fault.to_string());
    assert_eq!(first, Some("ended".to_owned()));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    let told = unmatched(&Sent::Path { path: path.to_string_lossy().into_owned(), size: 7 });
    let second = read_file(converters.as_ref(), "note.log", &path, 7).map_err(|fault| fault.to_string())?;
    assert_eq!(second, Readout::whole(vec![paragraph(&told)]));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    let third = read_file(converters.as_ref(), "note.log", &path, 7).map_err(|fault| fault.to_string())?;
    assert_eq!(third, second);
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    Ok(())
}
