use std::process::{Command, Stdio};

use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::inside::ReadTerms;
use sift_proto::stream::{receive, send};

use crate::hanging::Killed;
use crate::rig::{Tested, converter, pdf_library};

pub(crate) fn pdf(pages: &[Option<&str>]) -> Vec<u8> {
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        Vec::new(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    let mut kids = Vec::new();
    for page in pages {
        let number = objects.len().saturating_add(1);
        kids.push(format!("{number} 0 R"));
        objects.push(dictionary(page.map(|_| number.saturating_add(1))));
        objects.extend(page.map(stream));
    }
    let tree = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes();
    objects.splice(1..2, [tree]);
    assembled(&objects)
}

fn dictionary(contents: Option<usize>) -> Vec<u8> {
    let reference = contents.map_or_else(String::new, |number| format!(" /Contents {number} 0 R"));
    let resources = "/Resources << /Font << /F1 3 0 R >> >>";
    format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] {resources}{reference} >>").into_bytes()
}

fn stream(line: &str) -> Vec<u8> {
    let data = format!("BT /F1 12 Tf 72 720 Td ({line}) Tj ET");
    format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len()).into_bytes()
}

fn assembled(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut file = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (number, body) in (1_u32..).zip(objects) {
        offsets.push(file.len());
        file.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        file.extend_from_slice(body);
        file.extend_from_slice(b"\nendobj\n");
    }
    let entries: Vec<String> = offsets.iter().map(|offset| format!("{offset:010} 00000 n \n")).collect();
    let size = objects.len().saturating_add(1);
    let tail = format!(
        "xref\n0 {size}\n0000000000 65535 f \n{}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        entries.concat(),
        file.len()
    );
    file.extend_from_slice(tail.as_bytes());
    file
}

#[test]
fn the_convert_worker_takes_no_argument_and_reads_with_the_library_beside_it() -> Tested {
    pdf_library()?;
    let mut worker = Command::new(converter()?);
    let nowhere = tempfile::tempdir()?;
    let named = nowhere.path().join("no-folder").join("no-library");
    let mut running = Killed(worker.arg(named).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?);
    let mut input = running.0.stdin.take().ok_or("an input")?;
    let call = Ticket { id: 1, urgent: false, budget_ms: 0 };
    let sent = Sent::Bytes(pdf(&[Some("amber reef")]));
    send(&mut input, &Message::Convert { call, name: "plan.pdf".to_owned(), sent, terms: ReadTerms::default() })?;
    drop(input);
    let mut output = running.0.stdout.take().ok_or("an output")?;
    let mut told = Vec::new();
    while let Some(message) = receive::<Message>(&mut output)? {
        told.push(format!("{message:?}"));
    }
    assert!(told.iter().any(|one| one.contains("amber reef")), "{told:?}");
    Ok(())
}
