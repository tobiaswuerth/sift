use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::ops::{
    SliceSpan, binary, concat_values, range_values, reshaped, scalar_f32, scalar_i64, shape_of, shape_part,
    shape_scalar, sliced_span, unsqueeze, vector_i64,
};
use crate::session::decoding::{AT_INPUT, REAL_INPUT};

const TO_THE_END: i64 = i64::MAX;
const SHUT_SINGLE: f32 = -1.0e30;
const SHUT_IN_HALF: f32 = -60_000.0;

pub(crate) struct ReaderLengths {
    pub(crate) rows: String,
    pub(crate) tokens: String,
    pub(crate) old: String,
    pub(crate) room: String,
    own: String,
    slot: String,
}

pub(crate) struct ReaderSeen {
    pub(crate) seen: String,
    pub(crate) key_written: String,
    pub(crate) value_written: String,
}

pub(crate) struct CacheNames<'a> {
    pub(crate) ids: &'a str,
    pub(crate) old_keys: &'a str,
    pub(crate) recent_keys: &'a str,
}

pub(crate) fn reader_lengths(builder: &mut Builder, names: &CacheNames<'_>) -> ReaderLengths {
    let shape = shape_of(builder, names.ids);
    let old_shape = shape_of(builder, names.old_keys);
    let recent_shape = shape_of(builder, names.recent_keys);
    let (zero, one) = (scalar_i64(builder, "zero", 0), scalar_i64(builder, "one", 1));
    let tokens = shape_scalar(builder, &shape, 1);
    let room = shape_scalar(builder, &recent_shape, 3);
    ReaderLengths {
        rows: shape_part(builder, &shape, 0),
        tokens: shape_part(builder, &shape, 1),
        old: shape_part(builder, &old_shape, 3),
        room: shape_part(builder, &recent_shape, 3),
        own: range_values(builder, &zero, &tokens, &one),
        slot: range_values(builder, &zero, &room, &one),
    }
}

fn own_seen(builder: &mut Builder, lengths: &ReaderLengths, real: &str) -> String {
    let end = vector_i64(builder, "to_the_end", &[TO_THE_END]);
    let real_own = sliced_span(builder, real, &SliceSpan { from: &lengths.old, until: &end, axis: 1 });
    let columns = unsqueeze(builder, &lengths.own, &[0]);
    let rows = unsqueeze(builder, &lengths.own, &[1]);
    let earlier = binary(builder, "LessOrEqual", &columns, &rows);
    let same = binary(builder, "Equal", &columns, &rows);
    let earlier = unsqueeze(builder, &earlier, &[0]);
    let real_own = unsqueeze(builder, &real_own, &[1]);
    let allowed = binary(builder, "And", &earlier, &real_own);
    let same = unsqueeze(builder, &same, &[0]);
    binary(builder, "Or", &allowed, &same)
}

fn spread(builder: &mut Builder, input: &str, lengths: &ReaderLengths, last: &str) -> String {
    let wanted = concat_values(builder, &[lengths.rows.clone(), lengths.tokens.clone(), last.to_owned()], 0);
    binary(builder, "Expand", input, &wanted)
}

pub(crate) fn reader_seen(builder: &mut Builder, lengths: &ReaderLengths) -> ReaderSeen {
    let zero = scalar_i64(builder, "zero", 0);
    let real = binary(builder, "Greater", REAL_INPUT, &zero);
    let start = vector_i64(builder, "from_the_start", &[0]);
    let real_old = sliced_span(builder, &real, &SliceSpan { from: &start, until: &lengths.old, axis: 1 });
    let real_old = unsqueeze(builder, &real_old, &[1]);
    let old_seen = spread(builder, &real_old, lengths, &lengths.old);
    let before = binary(builder, "Less", &lengths.slot, AT_INPUT);
    let flat = vector_i64(builder, "one_row", &[1, 1, -1]);
    let before = reshaped(builder, &before, &flat);
    let recent_seen = spread(builder, &before, lengths, &lengths.room);
    let own = own_seen(builder, lengths, &real);
    let all = concat_values(builder, &[old_seen, recent_seen, own], 2);
    let written = binary(builder, "Equal", &lengths.slot, AT_INPUT);
    let across = vector_i64(builder, "across", &[1, 1, 1, -1]);
    let down = vector_i64(builder, "down", &[1, 1, -1, 1]);
    ReaderSeen {
        seen: unsqueeze(builder, &all, &[1, 2]),
        key_written: reshaped(builder, &written, &across),
        value_written: reshaped(builder, &written, &down),
    }
}

pub(crate) fn shut(builder: &mut Builder) -> Result<String, PackFault> {
    let floor = if builder.precision().is_half() { SHUT_IN_HALF } else { SHUT_SINGLE };
    scalar_f32(builder, "shut_value", floor)
}
