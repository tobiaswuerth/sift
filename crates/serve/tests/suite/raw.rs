use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::net::TcpStream;

use sift_testkit::clock::until;
use sift_testkit::wire::Response;

pub(crate) fn head(first: &str, token: &str, fields: &str) -> String {
    format!("{first}\r\nHost: x\r\nAuthorization: Bearer {token}\r\n{fields}\r\n")
}

pub(crate) fn drained(stream: &TcpStream) -> io::Result<Vec<u8>> {
    stream.set_nonblocking(true)?;
    let got = RefCell::new(Vec::new());
    until(|| {
        let mut chunk = [0_u8; 4096];
        match (&*stream).read(&mut chunk) {
            Ok(0) => true,
            Ok(count) => {
                got.borrow_mut().extend(chunk.iter().take(count));
                false
            }
            Err(error) => error.kind() != io::ErrorKind::WouldBlock,
        }
    });
    Ok(got.into_inner())
}

pub(crate) fn sent(address: &str, bytes: &[u8]) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect(address)?;
    stream.write_all(bytes)?;
    Ok(stream)
}

pub(crate) fn status_of(raw: &[u8]) -> Option<u16> {
    let text = String::from_utf8_lossy(raw);
    text.split(' ').nth(1).and_then(|status| status.parse().ok())
}

pub(crate) fn answer(raw: &[u8]) -> Response {
    let split = raw.windows(4).position(|window| window == b"\r\n\r\n").map_or(raw.len(), |end| end.saturating_add(4));
    let (head, body) = raw.split_at(split);
    Response { status: status_of(head).unwrap_or_default(), body: body.to_vec() }
}

pub(crate) fn talked(address: &str, bytes: &[u8]) -> io::Result<Vec<u8>> {
    let stream = sent(address, bytes)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    drained(&stream)
}
