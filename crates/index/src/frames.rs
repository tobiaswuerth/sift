use mzstd::decompressor::{FrameHeaderInfo, FrameKind};
use mzstd::{Compressor, DecodeLimits, DecoderConfig, Decompressor, EncoderConfig, FrameFormat, FrameMode, Level};
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_store::failure::Failure;

pub const MOST_FRAME: u64 = 1 << 27;
pub const FRAME_TARGET: usize = 64 << 10;
const WINDOW_LOG: u8 = 27;
const LEVEL: i32 = 3;
const COMPRESSION: &str = "a text frame could not be compressed";

pub fn squeezed(bytes: &[u8]) -> Result<Vec<u8>, Failure> {
    let level = Level::try_from(LEVEL).map_err(refused)?;
    let config = EncoderConfig::new().with_level(level).with_content_size(true).with_checksum(true);
    squeezing(config, bytes)
}

pub fn squeezing(config: EncoderConfig, bytes: &[u8]) -> Result<Vec<u8>, Failure> {
    let mut compressor = Compressor::new(config).map_err(refused)?;
    compressor.compress(bytes).map_err(refused)
}

pub fn restored(bytes: &[u8], raw: u64) -> Result<Vec<u8>, Damaged> {
    let header = FrameHeaderInfo::parse(bytes, FrameFormat::Standard).map_err(broken)?;
    let sound = header.kind == FrameKind::Zstandard
        && header.content_size == Some(raw)
        && header.dictionary_id.is_none()
        && header.checksum
        && header.window_size <= MOST_FRAME
        && header.header_size <= bytes.len();
    if !sound {
        return Err(Damaged);
    }
    let limits = DecodeLimits::default()
        .with_max_window_log(WINDOW_LOG)
        .map_err(broken)?
        .with_max_output_bytes(Some(MOST_FRAME));
    let config = DecoderConfig::default().with_frame_mode(FrameMode::Single).with_limits(limits);
    let decoded = Decompressor::new(config).decompress(bytes).map_err(broken)?;
    if wide(decoded.len()) == raw { Ok(decoded) } else { Err(Damaged) }
}

fn broken<T>(_fault: T) -> Damaged {
    Damaged
}

fn refused<T>(_fault: T) -> Failure {
    Failure::Refused { path: std::path::PathBuf::new(), reason: COMPRESSION.to_owned() }
}

pub fn sealed(raw: &[u8]) -> Result<Vec<u8>, Failure> {
    let mut writer = Writer::default();
    writer.number(wide(raw.len()));
    writer.raw(&squeezed(raw)?);
    Ok(writer.finish())
}

pub fn unsealed(packed: &[u8], most: u64) -> Result<Vec<u8>, Damaged> {
    let mut reader = Reader::new(packed);
    let length = reader.number()?;
    if length > most { Err(Damaged) } else { restored(reader.rest(), length) }
}
