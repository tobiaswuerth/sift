const CONTINUE: u8 = 0x80;
const PAYLOAD: u64 = 0x7f;
const PAYLOAD_BITS: u32 = 7;
const KEY_BITS: u32 = 3;
const WIRE_VARINT: u64 = 0;
const WIRE_LENGTH: u64 = 2;
const WIRE_FIXED32: u64 = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emitter {
    written: Vec<u8>,
}

impl Emitter {
    pub fn varint(&mut self, value: u64) {
        let mut rest = value;
        while rest > PAYLOAD {
            let [low, ..] = rest.to_le_bytes();
            self.written.push(low | CONTINUE);
            rest >>= PAYLOAD_BITS;
        }
        let [last, ..] = rest.to_le_bytes();
        self.written.push(last);
    }

    fn key(&mut self, number: u32, wire: u64) {
        self.varint(u64::from(number) << KEY_BITS | wire);
    }

    pub fn natural(&mut self, number: u32, value: u64) {
        self.key(number, WIRE_VARINT);
        self.varint(value);
    }

    pub fn integer(&mut self, number: u32, value: i64) {
        self.natural(number, u64::from_le_bytes(value.to_le_bytes()));
    }

    pub fn float(&mut self, number: u32, value: f32) {
        self.key(number, WIRE_FIXED32);
        self.written.extend_from_slice(&value.to_le_bytes());
    }

    pub fn bytes(&mut self, number: u32, payload: &[u8]) {
        self.key(number, WIRE_LENGTH);
        self.varint(sift_core::num::wide(payload.len()));
        self.written.extend_from_slice(payload);
    }

    pub fn text(&mut self, number: u32, text: &str) {
        self.bytes(number, text.as_bytes());
    }

    pub fn message(&mut self, number: u32, inner: &Self) {
        self.bytes(number, &inner.written);
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.written
    }
}
