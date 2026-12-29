use sift_convert::ConvertFault;
use sift_testkit::converter::read_whole;

use crate::office::Tested;
use crate::pdf_hostile::recovered;
use crate::pdf_hostile::sound_pdf;
use crate::pdf_hostile::sound_readout;
use crate::pdf_hostile::started;
use crate::pdf_kit::installed;
use crate::pdf_kit::stream;
use crate::pdf_kit::with_content;

const UNIT_REPEATS: usize = 1_040_449;

const SPACES_PER_UNIT: usize = 258 * 8;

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
