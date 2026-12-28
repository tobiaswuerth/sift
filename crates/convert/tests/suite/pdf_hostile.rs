use std::path::Path;
use std::time::Duration;

use sift_convert::{ConvertFault, Converter, PdfLibrary, Process};
use sift_core::num::far;
use sift_core::place::Place;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::{Body, Readout, sound};
use sift_testkit::converter::read_whole;
use sift_testkit::seeded::Seeded;

use crate::clock;
use crate::office::Tested;
use crate::pdf_kit::{
    Pdf, assembled, crowded, fields, installed, paragraph_blocks, read_via, readout, real_library, refusal_via, stream,
    with_content,
};

const UNREADABLE: &str = "is not a PDF that can be read";
const NO_PAGE_LOADED: &str =
    "is not a PDF that can be read: none of its 1 pages can be loaded (the PDF library gives no reason)";
const TOO_MANY: &str = "holds more than 20,000 pages: split it";
const LOCKED: &str = "is protected by a password: save it without one";
const MOST_PAGES: usize = 20_000;
const CAP: u64 = 1 << 30;
const SHORT_PATIENCE: Duration = Duration::from_secs(8);
const UNIT_REPEATS: usize = 1_040_449;
const SPACES_PER_UNIT: usize = 258 * 8;
const ROUNDS: usize = 100;
const GRAFTS: [&str; 8] = [
    " /Kids [2 0 R 2 0 R] ",
    " /Count 2147483647 ",
    " /Length 99999999 ",
    " /Filter /FlateDecode ",
    " /Parent 4 0 R ",
    " /Encrypt 1 0 R ",
    " 0 R ",
    " /Type /Pages ",
];

fn sound_pdf() -> Pdf {
    Pdf::new().page(&["Harbor lights"]).page(&["Northvale pier"]).described("Harbor Plan", "Ada Example")
}

fn sound_readout() -> Readout {
    readout(
        "",
        fields(Some("Harbor Plan"), Some("Ada Example"), 2, 0),
        paragraph_blocks(&["Harbor lights", "Northvale pier"]),
    )
}

fn started(program: &Path) -> Tested<Process> {
    Ok(Process::start(program, SHORT_PATIENCE, Some(CAP), clock()).map_err(|fault| fault.to_string())?)
}

fn recovered(program: &Path, worker: Process) -> Tested<Process> {
    if worker.broken().is_some() { started(program) } else { Ok(worker) }
}

fn locked() -> Vec<u8> {
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>".to_vec(),
        b"<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O (abcdefghijklmnopqrstuvwxyzabcdef) \
          /U (abcdefghijklmnopqrstuvwxyzabcdef) >>"
            .to_vec(),
    ];
    assembled(&objects, "/Encrypt 4 0 R /ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]")
}

fn bits(value: u32, count: u32) -> Vec<bool> {
    (0..count).rev().map(|place| (value >> place) & 1 == 1).collect()
}

fn packed(bits: &[bool]) -> Vec<u8> {
    bits.chunks(8)
        .map(|chunk| chunk.iter().enumerate().fold(0_u8, |held, (place, set)| held | (u8::from(*set) << place)))
        .collect()
}

fn adler(count: u128) -> [u8; 4] {
    let first = count.saturating_mul(32).saturating_add(1) % 65521;
    let triangle = count.saturating_mul(count.saturating_add(1)).checked_div(2).unwrap_or(0);
    let second = count.saturating_add(triangle.saturating_mul(32)) % 65521;
    u32::try_from((second << 16) | first).unwrap_or(0).to_be_bytes()
}

fn flate_spaces() -> Vec<u8> {
    let long_match: Vec<bool> = [bits(0xC5, 8), bits(0, 5)].concat();
    let prefix = [vec![true, true, false], bits(0x50, 8), long_match.clone()].concat();
    let unit: Vec<bool> = long_match.repeat(8);
    let body = [packed(&prefix), packed(&unit).repeat(UNIT_REPEATS), vec![0_u8]].concat();
    let unpacked =
        u128::try_from(1_usize.saturating_add(SPACES_PER_UNIT.saturating_mul(UNIT_REPEATS)).saturating_add(258))
            .unwrap_or(0);
    [vec![0x78, 0x01], body, adler(unpacked).to_vec()].concat()
}

fn looping() -> Vec<Vec<u8>> {
    let direct =
        vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), b"<< /Type /Pages /Kids [2 0 R] /Count 1 >>".to_vec()];
    let around = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Pages /Parent 2 0 R /Kids [2 0 R] /Count 1 >>".to_vec(),
    ];
    vec![assembled(&direct, ""), assembled(&around, "")]
}

#[test]
fn bytes_that_are_no_pdf_an_empty_file_and_a_cut_file_are_refused_as_unreadable() -> Tested<()> {
    let whole = sound_pdf().bytes();
    let cut = whole.get(..whole.len() / 4).ok_or("a cut")?.to_vec();
    let mut library = real_library();
    for (label, bytes) in [("text", b"not a pdf at all".to_vec()), ("empty", Vec::new()), ("cut", cut)] {
        let said = refusal_via(&mut library, bytes)?;
        assert!(said.starts_with(&format!("{UNREADABLE}: ")), "{label}: {said}");
    }
    Ok(())
}

#[test]
fn more_than_twenty_thousand_pages_are_refused_and_exactly_that_many_are_read() -> Tested<()> {
    let mut library = real_library();
    assert_eq!(refusal_via(&mut library, Pdf::new().blank(MOST_PAGES.saturating_add(1)).bytes())?, TOO_MANY);
    let read = read_via(&mut library, "plan.pdf", Sent::Bytes(Pdf::new().blank(MOST_PAGES).bytes()))?;
    assert_eq!(read, vec![readout("", fields(None, None, 20_000, 20_000), Vec::new())]);
    Ok(())
}

#[test]
fn a_paragraph_of_a_page_that_is_longer_than_a_block_is_cut_into_blocks_of_that_page() -> Tested<()> {
    let read = read_via(&mut real_library(), "a.pdf", Sent::Bytes(crowded(1, &"A".repeat(100), 8, 512)))?;
    let Some(Body::Blocks(pieces)) = read.first().map(|one| &one.body) else { return Err("blocks".into()) };
    let fits = |piece: &Piece| piece.text.len() <= 512 << 10 && piece.place == Some(Place::Page(1));
    assert_eq!((pieces.len() > 1, pieces.iter().all(fits)), (true, true));
    Ok(())
}

#[test]
fn a_password_protected_file_is_refused_with_the_password_sentence() -> Tested<()> {
    assert_eq!(refusal_via(&mut real_library(), locked())?, LOCKED);
    Ok(())
}

#[test]
fn a_library_that_failed_to_open_is_tried_again_for_the_next_file() -> Tested<()> {
    let mut library = PdfLibrary::at(None);
    assert!(refusal_via(&mut library, sound_pdf().bytes())?.starts_with("cannot be read"));
    assert!(refusal_via(&mut library, sound_pdf().bytes())?.starts_with("cannot be read"));
    Ok(())
}

#[test]
fn a_content_stream_that_unpacks_to_gigabytes_ends_the_file_and_the_next_file_is_read() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let program = installed(folder.path())?;
    let bomb = with_content(stream("/Filter /FlateDecode", &flate_spaces()));
    let worker = started(&program)?;
    let outcome = read_whole(&worker, "bomb.pdf", bomb);
    assert!(matches!(outcome, Err(ConvertFault::Ended(_) | ConvertFault::Refused(_))), "{outcome:?}");
    let worker = recovered(&program, worker)?;
    let next = read_whole(&worker, "next.pdf", sound_pdf().bytes()).map_err(|fault| fault.to_string())?;
    assert_eq!(next, vec![sound_readout()]);
    Ok(())
}

#[test]
fn a_page_tree_that_loops_ends_the_file_and_the_next_file_is_read() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let program = installed(folder.path())?;
    let mut worker = started(&program)?;
    for bytes in looping() {
        let outcome = read_whole(&worker, "loop.pdf", bytes);
        assert_eq!(outcome, Err(ConvertFault::Refused(NO_PAGE_LOADED.to_owned())));
        worker = recovered(&program, worker)?;
        let next = read_whole(&worker, "next.pdf", sound_pdf().bytes()).map_err(|fault| fault.to_string())?;
        assert_eq!(next, vec![sound_readout()]);
    }
    Ok(())
}

fn drawn(random: &mut Seeded, length: usize) -> usize {
    far(random.below(u64::try_from(length).unwrap_or(u64::MAX)))
}

fn grafted(random: &mut Seeded, base: &[u8]) -> Vec<u8> {
    let at = drawn(random, base.len());
    let fragment = GRAFTS.get(drawn(random, GRAFTS.len())).copied().unwrap_or_default();
    [base.get(..at).unwrap_or_default(), fragment.as_bytes(), base.get(at..).unwrap_or_default()].concat()
}

fn enlarged(random: &mut Seeded, base: &[u8]) -> Vec<u8> {
    let digits: Vec<usize> = (0..base.len()).filter(|at| base.get(*at).is_some_and(u8::is_ascii_digit)).collect();
    let at = digits.get(drawn(random, digits.len())).copied().unwrap_or_default();
    [base.get(..at).unwrap_or_default(), b"99999999999", base.get(at..).unwrap_or_default()].concat()
}

pub(crate) fn mutated(random: &mut Seeded, base: &[u8], round: usize) -> Vec<u8> {
    let mut bytes = base.to_vec();
    match round.checked_rem(5) {
        Some(0) => {
            let at = drawn(random, bytes.len());
            let change = u8::try_from(random.below(255).saturating_add(1)).unwrap_or(1);
            if let Some(byte) = bytes.get_mut(at) {
                *byte ^= change;
            }
            bytes
        }
        Some(1) => {
            bytes.truncate(drawn(random, bytes.len()));
            bytes
        }
        Some(2) => {
            let length = drawn(random, 128);
            [b"%PDF-1.4\n".to_vec(), random.bytes(length)].concat()
        }
        Some(3) => enlarged(random, base),
        _ => grafted(random, base),
    }
}

#[test]
fn hostile_pdf_files_are_read_or_refused() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let program = installed(folder.path())?;
    let base = sound_pdf().bytes();
    let mut random = Seeded::new(0x7d5f_0c31);
    let mut worker = started(&program)?;
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let bytes = mutated(&mut random, &base, round);
        let sound_answer = match read_whole(&worker, "mutant.pdf", bytes) {
            Ok(readouts) => sound(&readouts),
            Err(fault) => !matches!(fault, ConvertFault::Unreachable(_)) && !fault.to_string().is_empty(),
        };
        if !sound_answer {
            violations.push(round);
        }
        worker = recovered(&program, worker)?;
    }
    assert_eq!(violations, Vec::<usize>::new());
    let last = read_whole(&worker, "next.pdf", base).map_err(|fault| fault.to_string())?;
    assert_eq!(last, vec![sound_readout()]);
    Ok(())
}
