pub const MOST_HOSTED: usize = 1 << 10;
pub const MOST_PRICES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DevicePlace {
    Card(u32),
    Processor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId {
    pub machine: u32,
    pub place: DevicePlace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelGroup(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hosting {
    pub model: ModelId,
    pub device: DeviceId,
}

impl Hosting {
    pub(crate) const fn on_card(self) -> bool {
        matches!(self.device.place, DevicePlace::Card(_))
    }
}
