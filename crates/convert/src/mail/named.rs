const FIRST_NAMED_ID: u16 = 0x8000;
const FIRST_LISTED_SET: usize = 3;
const NAMED_BY_TEXT: u16 = 1;
const NAME_ENTRY: usize = 8;
const SET_BYTES: usize = 16;

pub(super) type PropertySet = [u8; SET_BYTES];

pub(super) const APPOINTMENT_SET: PropertySet = [0x02, 0x20, 0x06, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
pub(super) const TASK_SET: PropertySet = [0x03, 0x20, 0x06, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
pub(super) const ADDRESS_SET: PropertySet = [0x04, 0x20, 0x06, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

#[derive(Clone, Copy)]
pub(super) struct NamedProperty {
    pub(super) set: PropertySet,
    pub(super) number: u32,
}

#[derive(Default)]
pub(super) struct NamedIds {
    pub(super) sets: Vec<u8>,
    pub(super) entries: Vec<u8>,
}

impl NamedIds {
    pub(super) fn ids(&self, properties: &[NamedProperty]) -> Vec<u16> {
        properties.iter().filter_map(|property| self.id(*property)).collect()
    }

    fn id(&self, property: NamedProperty) -> Option<u16> {
        let entries = self.entries.as_chunks::<NAME_ENTRY>().0;
        let place =
            entries.iter().find_map(|[first, second, third, fourth, set_low, set_high, place_low, place_high]| {
                let set = u16::from_le_bytes([*set_low, *set_high]);
                let numbered = set & NAMED_BY_TEXT == 0
                    && u32::from_le_bytes([*first, *second, *third, *fourth]) == property.number;
                let named = numbered && self.listed(set >> 1) == Some(property.set);
                named.then(|| u16::from_le_bytes([*place_low, *place_high]))
            });
        place.and_then(|place| FIRST_NAMED_ID.checked_add(place))
    }

    fn listed(&self, set: u16) -> Option<PropertySet> {
        let at = usize::from(set).checked_sub(FIRST_LISTED_SET)?;
        self.sets.as_chunks::<SET_BYTES>().0.get(at).copied()
    }
}
