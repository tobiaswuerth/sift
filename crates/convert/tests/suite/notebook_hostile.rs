use sift_proto::converting::Sent;
use sift_proto::readout::Readout;
use sift_testkit::seeded::Seeded;

use crate::mail_hostile::violations;
use crate::office::{Tested, read_sent};

const DEPTH: usize = 100_000;
const SOUND: &str = concat!(
    r##"{"nbformat":4,"metadata":{"language":"python"},"cells":["##,
    r##"{"cell_type":"markdown","source":["# Harbor\n","Ferries leave."]},"##,
    r##"{"cell_type":"code","source":"a = 1","outputs":[{"output_type":"stream","text":["1\n"]},"##,
    r##"{"output_type":"error","ename":"ValueError","evalue":"no tide"}]},"##,
    r##"{"cell_type":"heading","level":2,"source":"Tides"}],"##,
    r##""worksheets":[{"cells":[{"cell_type":"code","input":"b","outputs":[{"data":{"text/plain":"2"}}]}]}]}"##,
);

fn read_notebook(bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent("notes.ipynb", Sent::Bytes(bytes))
}

fn answered(json: String) -> bool {
    match read_notebook(json.into_bytes()) {
        Ok(readouts) => readouts.len() == 1,
        Err(reason) => reason.to_string().starts_with("is not a notebook that can be read"),
    }
}

#[test]
fn hostile_notebooks_are_read_or_refused() {
    let mut random = Seeded::new(0x6e62_0401);
    let found = violations(&mut random, SOUND.as_bytes(), read_notebook);
    let open = "[".repeat(DEPTH);
    let closed = "]".repeat(DEPTH);
    let deep = [
        open.clone(),
        format!("{}{}", "{\"a\":".repeat(DEPTH), "}".repeat(DEPTH)),
        format!("{{\"metadata\":{open}{closed}}}"),
        format!("{{\"cells\":[{{\"source\":{open}{closed}}}]}}"),
        format!("{{\"cells\":{open}{closed}}}"),
    ];
    assert_eq!((found, deep.map(answered)), (Vec::new(), [true; 5]));
}
