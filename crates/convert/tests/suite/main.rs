mod office;
mod office_excel;
mod office_excel_format;
mod office_excel_more;
mod office_excel_hostile;
mod office_word;
mod office_powerpoint;
mod office_hostile;
mod office_word_more;
mod office_powerpoint_more;
mod office_xml;
mod office_archive;
mod office_links;
mod office_limits;
mod parse;
mod worker;
mod managers;

use std::error::Error;
use std::io::{self, Read, Write};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_convert::Process;
use sift_core::hash::checksum;
use sift_proto::message::Message;
use sift_proto::stream::{receive, send};

pub(crate) type Tested = Result<(), Box<dyn Error + Send + Sync>>;

pub(crate) const PATIENCE: Duration = Duration::from_secs(5);

pub(crate) fn server(
    script: impl FnOnce(&mut dyn Read, &mut dyn Write) -> Tested + Send + 'static,
    patience: Duration,
) -> Result<(Process, JoinHandle<Tested>), Box<dyn Error + Send + Sync>> {
    let (from_client_read, from_client_write) = io::pipe()?;
    let (to_client_read, to_client_write) = io::pipe()?;
    let running = std::thread::spawn(move || {
        let mut from = from_client_read;
        let mut to = to_client_write;
        script(&mut from, &mut to)
    });
    let worker = Process::paired(Box::new(from_client_write), Box::new(to_client_read), patience)?;
    Ok((worker, running))
}

pub(crate) fn finished(server: JoinHandle<Tested>) -> Tested {
    server.join().map_err(|_panicked| "the fake converter panicked")?
}

pub(crate) fn framed(body: &[u8]) -> Vec<u8> {
    let length = u64::try_from(body.len()).unwrap_or(u64::MAX);
    let header = [length.to_le_bytes(), checksum(body).to_le_bytes()].concat();
    [header, body.to_vec()].concat()
}

pub(crate) fn drain(from: &mut dyn Read) -> Tested {
    while receive(from)?.is_some() {}
    Ok(())
}

pub(crate) fn answer(to: &mut dyn Write, message: &Message) -> Tested {
    Ok(send(to, message)?)
}
