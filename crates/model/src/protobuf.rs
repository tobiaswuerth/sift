use sift_core::num::far;

const CONTINUE: u8 = 0x80;
const PAYLOAD: u64 = 0x7f;
const PAYLOAD_BITS: u32 = 7;
const KEY_BITS: u32 = 3;
const WIRE_VARINT: u64 = 0;
const WIRE_EIGHT: u64 = 1;
const WIRE_LENGTH: u64 = 2;
const WIRE_FOUR: u64 = 5;
const WIRE_MASK: u64 = 0x7;
const MOST_VARINT: usize = 10;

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

    pub fn field(&mut self, field: &MessageField<'_>) {
        self.written.extend_from_slice(field.whole);
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.written
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageField<'a> {
    pub number: u64,
    pub whole: &'a [u8],
    pub body: &'a [u8],
}

struct Varint {
    value: u64,
    size: usize,
}

fn read_varint(bytes: &[u8]) -> Option<Varint> {
    let mut value = 0_u64;
    for ((size, byte), shift) in (1_usize..=MOST_VARINT).zip(bytes).zip((0_u32..).step_by(7)) {
        value |= (u64::from(*byte) & PAYLOAD).checked_shl(shift)?;
        if byte & CONTINUE == 0 {
            return Some(Varint { value, size });
        }
    }
    None
}

impl MessageField<'_> {
    #[must_use]
    pub fn is(&self, number: u32) -> bool {
        self.number == u64::from(number)
    }

    #[must_use]
    pub fn natural(&self) -> Option<u64> {
        read_varint(self.body).map(|read| read.value)
    }
}

fn first_field(message: &[u8]) -> Option<MessageField<'_>> {
    let key = read_varint(message)?;
    let after = message.get(key.size..)?;
    let [start, length] = match key.value & WIRE_MASK {
        WIRE_VARINT => [0, read_varint(after)?.size],
        WIRE_EIGHT => [0, 8],
        WIRE_FOUR => [0, 4],
        WIRE_LENGTH => read_varint(after).map(|read| [read.size, far(read.value)])?,
        _ => return None,
    };
    let end = start.checked_add(length)?;
    let whole = message.get(..key.size.checked_add(end)?)?;
    Some(MessageField { number: key.value >> KEY_BITS, whole, body: after.get(start..end)? })
}

#[must_use]
pub fn fields(message: &[u8]) -> Option<Vec<MessageField<'_>>> {
    let (mut held, mut rest) = (Vec::new(), message);
    while !rest.is_empty() {
        let field = first_field(rest)?;
        rest = rest.get(field.whole.len()..)?;
        held.push(field);
    }
    Some(held)
}
