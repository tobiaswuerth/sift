use std::io::{self, Cursor, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_infer::work::pictures::PictureMeans;
use sift_infer::work::serving::{NewsOut, WorkerMeans, serve};
use sift_proto::calls::{CallWork, CropAsked, MOST_CROPS, MOST_OUTLINED, MOST_ROWS};
use sift_proto::page::Picture;
use sift_proto::stream::{receive, send};
use sift_proto::wired::TalkMessage;
use sift_proto::worker::{MOST_PATH, WorkerNews, WorkerOrder};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::session::runtime;
use crate::talk::{called, hello, loading};

const ROUNDS: u32 = 300;
const ORDER_LOAD: u8 = 42;
const ORDER_CALL: u8 = 44;

struct Raw(Vec<u8>);

impl TalkMessage for Raw {
    fn write(&self, writer: &mut Writer) {
        writer.raw(&self.0);
    }

    fn read(_reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        Err(Damaged)
    }
}

#[derive(Clone, Default)]
struct Kept {
    begun: Vec<u8>,
    whole: Arc<Mutex<Vec<u8>>>,
}

impl Write for Kept {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.begun.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        locked(&self.whole).append(&mut self.begun);
        Ok(())
    }
}

fn served(wire: Vec<u8>) -> Result<(Option<io::ErrorKind>, Vec<WorkerNews>), Box<dyn std::error::Error>> {
    let kept = Kept::default();
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let means = WorkerMeans {
        runtime: runtime()?.clone(),
        providers: PathBuf::from("providers"),
        files: Arc::new(Disk::from(Arc::clone(&clock))),
        clock,
        checks: None,
        out: Arc::new(NewsOut::new(Box::new(kept.clone()))),
        pictures: PictureMeans::threads(),
    };
    let ended = serve(Cursor::new(wire), means).err().map(|error| error.kind());
    let written = locked(&kept.whole).clone();
    let mut from = written.as_slice();
    let mut news = Vec::new();
    while let Some(said) = receive::<WorkerNews>(&mut from)? {
        news.push(said);
    }
    Ok((ended, news))
}

fn counted(tag: u8, work: Option<u8>, count: u64) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.byte(tag);
    if let Some(work) = work {
        writer.number(1);
        writer.number(1);
        writer.byte(0);
        writer.byte(work);
    }
    writer.number(count);
    writer.finish()
}

fn long_path() -> Vec<u8> {
    let mut writer = Writer::default();
    writer.byte(ORDER_LOAD);
    writer.number(1);
    writer.byte(0);
    writer.text(&"a".repeat(MOST_PATH + 1));
    writer.finish()
}

fn sound(seeded: &mut Seeded) -> Result<WorkerOrder, Box<dyn std::error::Error>> {
    let picture = Picture::new(4, 4, seeded.bytes(48))?;
    let model = u32::try_from(seeded.below(3))?;
    let id = seeded.below(1000);
    Ok(match seeded.below(8) {
        0 => hello(),
        1 => WorkerOrder::Unload { model },
        2 => WorkerOrder::Turn { model },
        3 => called(id, model, CallWork::Encode { rows: vec![vec![u32::try_from(seeded.below(100))?]] }),
        4 => called(id, model, CallWork::Rank { pairs: Vec::new() }),
        5 => called(id, model, CallWork::Outline { pages: vec![picture], lines: Some(model) }),
        6 => {
            let crops = vec![CropAsked { task: sift_core::page::DecoderTask::Text, picture }];
            called(id, model, CallWork::Read { crops })
        }
        _ => called(id, model, CallWork::Describe { crops: vec![picture] }),
    })
}

fn framed(order: &WorkerOrder) -> Result<Vec<u8>, io::Error> {
    let mut wire = Vec::new();
    send(&mut wire, order)?;
    Ok(wire)
}

fn body_of(order: &WorkerOrder) -> Result<Vec<u8>, io::Error> {
    Ok(framed(order)?.split_off(16))
}

fn damaged(seeded: &mut Seeded) -> Result<(u64, Vec<u8>), Box<dyn std::error::Error>> {
    let order = sound(seeded)?;
    let mut wire = framed(&order)?;
    let kind = seeded.below(5);
    match kind {
        0 => {
            let count = usize::try_from(seeded.below(200))?;
            wire = seeded.bytes(count);
        }
        1 => {
            let keep = usize::try_from(seeded.below(u64::try_from(wire.len())?))?;
            wire.truncate(keep);
        }
        2 => {
            let at = usize::try_from(seeded.below(u64::try_from(wire.len())?))?;
            let byte = wire.get_mut(at).ok_or("a byte")?;
            *byte ^= 1 << seeded.below(8);
        }
        3 => {
            let mut body = body_of(&order)?;
            let at = usize::try_from(seeded.below(u64::try_from(body.len())?))?;
            *body.get_mut(at).ok_or("a byte")? = u8::try_from(seeded.below(256))?;
            if body.first() != Some(&ORDER_LOAD) {
                wire = Vec::new();
                send(&mut wire, &Raw(body))?;
            }
        }
        _ => {
            let count = usize::try_from(seeded.below(64))?;
            let mut body = vec![ORDER_CALL];
            body.extend(seeded.bytes(count));
            wire = Vec::new();
            send(&mut wire, &Raw(body))?;
        }
    }
    Ok((kind, wire))
}

#[test]
fn hostile_orders_are_read_or_refused() -> Tested {
    let mut seeded = Seeded::new(23);
    let mut met = [0_u32; 5];
    for _ in 0..ROUNDS {
        let (kind, hostile) = damaged(&mut seeded)?;
        let mut wire = framed(&hello())?;
        wire.extend(hostile);
        let (ended, news) = served(wire)?;
        assert!(matches!(ended, None | Some(io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof)), "{ended:?}");
        assert!(matches!(news.first(), Some(WorkerNews::Greeted { .. })), "{news:?}");
        *met.get_mut(usize::try_from(kind)?).ok_or("a kind")? += 1;
    }
    assert!(met.iter().all(|met| *met > 20), "{met:?}");
    Ok(())
}

#[test]
fn counts_over_their_bounds_and_a_path_over_its_bound_end_the_worker_as_damaged() -> Tested {
    let rows = counted(ORDER_CALL, Some(0), MOST_ROWS + 1);
    let outlined = counted(ORDER_CALL, Some(2), MOST_OUTLINED + 1);
    let crops = counted(ORDER_CALL, Some(3), MOST_CROPS + 1);
    let described = counted(ORDER_CALL, Some(4), MOST_CROPS + 1);
    for body in [rows, outlined, crops, described, long_path(), vec![99]] {
        let mut wire = framed(&hello())?;
        send(&mut wire, &Raw(body.clone()))?;
        wire.extend(framed(&hello())?);
        let (ended, news) = served(wire)?;
        assert_eq!((ended, news.len()), (Some(io::ErrorKind::InvalidData), 1), "{body:?}");
    }
    Ok(())
}

#[test]
fn a_load_of_a_path_that_holds_nothing_is_not_waited_for_once_the_input_ends() -> Tested {
    let mut wire = framed(&hello())?;
    let nowhere = std::path::Path::new("no such package");
    let order = loading(1, sift_proto::worker::ModelKind::Lines, nowhere, crate::talk::graph_form(), 0);
    wire.extend(framed(&order)?);
    let (ended, news) = served(wire)?;
    assert_eq!(ended, None);
    assert!(matches!(news.first(), Some(WorkerNews::Greeted { .. })), "{news:?}");
    Ok(())
}
