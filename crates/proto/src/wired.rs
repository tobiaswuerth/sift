use sift_core::wire::{Damaged, Reader, Writer};

pub trait Wired: Sized {
    fn encode(&self) -> Vec<u8>;

    fn decode(bytes: &[u8]) -> Result<Self, Damaged>;
}

pub trait TalkMessage: Sized {
    fn write(&self, writer: &mut Writer);

    fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged>;
}

impl<Message: TalkMessage> Wired for Message {
    fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        self.write(&mut writer);
        writer.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, Damaged> {
        let mut reader = Reader::new(bytes);
        let read = Self::read(&mut reader)?;
        if reader.is_empty() { Ok(read) } else { Err(Damaged) }
    }
}
