#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatFault {
    Full { came: usize, free: usize },
    Midway { at: usize },
    Unfolded { room: usize },
}
