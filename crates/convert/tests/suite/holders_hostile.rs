use sift_proto::converting::Sent;
use sift_proto::readout::Readout;
use sift_testkit::seeded::Seeded;

use crate::mail_hostile::violations;
use crate::office::{Tested, read_sent};
use crate::zipped::{archive, read};

const PAGE: &str = concat!(
    "<html><head><title>Tide tables</title><style>p { color: red }</style></head><body>",
    "<h1>Spring tides</h1><p>The mill is reached twice a month &amp; never in June.</p>",
    "<ul><li>north quay</li><li hidden>south quay</li></ul>",
    "<table><tr><th colspan=\"2\">Heights</th></tr><tr><td>spring</td><td>4.2</td></tr></table>",
    "<script>var s = \"</p>\";</script><pre>  kept as written</pre></body></html>",
);

fn read_page(bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent("page.html", Sent::Bytes(bytes))
}

#[test]
fn hostile_web_pages_are_read_or_refused() {
    let found = violations(&mut Seeded::new(0x6d41_0303), PAGE.as_bytes(), read_page);
    assert_eq!(found, Vec::<usize>::new());
}

#[test]
fn hostile_zip_archives_are_read_or_refused() -> Tested<()> {
    let inner = archive(&[("deep.txt", b"Deep words\n")])?;
    let valid = archive(&[("notes.txt", b"Words\n"), ("page.html", PAGE.as_bytes()), ("inner.zip", &inner)])?;
    assert_eq!(violations(&mut Seeded::new(0x6d41_0304), &valid, read), Vec::<usize>::new());
    Ok(())
}
