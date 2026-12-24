use std::collections::VecDeque;
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

pub const MOST_CALLERS: usize = 64;
pub const MOST_ARRIVALS: usize = 64;
pub const MOST_UNGREETED: usize = 512;
const LEAVING_WAIT: Duration = Duration::from_secs(5);

struct Ungreeted {
    number: u64,
    stream: TcpStream,
}

#[derive(Default)]
struct Seated {
    arrivals: VecDeque<Ungreeted>,
    hung_up: usize,
    greeted: usize,
    next: u64,
}

impl Seated {
    fn ungreeted(&self) -> usize {
        self.arrivals.len().saturating_add(self.hung_up)
    }
}

#[derive(Default)]
pub(crate) struct CallerSeats {
    held: Mutex<Seated>,
    freed: Condvar,
}

enum CallerPlace {
    Arrived(u64),
    Greeted,
}

pub(crate) struct CallerSeat {
    seats: Arc<CallerSeats>,
    place: CallerPlace,
}

impl CallerSeats {
    pub(crate) fn make_room(&self) -> bool {
        let mut held = locked(&self.held);
        if held.arrivals.len() < MOST_ARRIVALS || held.ungreeted() >= MOST_UNGREETED {
            return false;
        }
        let Some(longest) = held.arrivals.pop_front() else { return false };
        held.hung_up = held.hung_up.saturating_add(1);
        drop(held);
        longest.stream.shutdown(Shutdown::Both).ok();
        true
    }

    pub(crate) fn seat(self: &Arc<Self>, stream: TcpStream) -> Option<CallerSeat> {
        let mut held = locked(&self.held);
        if held.ungreeted() >= MOST_UNGREETED {
            return None;
        }
        let number = held.next;
        held.next = number.saturating_add(1);
        held.arrivals.push_back(Ungreeted { number, stream });
        drop(held);
        Some(CallerSeat { seats: Arc::clone(self), place: CallerPlace::Arrived(number) })
    }

    pub(crate) fn await_leaving(&self) {
        let seated = |held: &mut Seated| held.greeted.saturating_add(held.hung_up) > 0 || !held.arrivals.is_empty();
        let left = awaited(&self.freed, locked(&self.held), LEAVING_WAIT, seated);
        drop(left);
    }
}

impl CallerSeat {
    fn leave(&self, held: &mut Seated) {
        match self.place {
            CallerPlace::Arrived(number) => match held.arrivals.iter().position(|arrival| arrival.number == number) {
                Some(place) => {
                    held.arrivals.remove(place);
                }
                None => held.hung_up = held.hung_up.saturating_sub(1),
            },
            CallerPlace::Greeted => held.greeted = held.greeted.saturating_sub(1),
        }
    }

    pub(crate) fn greet(&mut self) -> bool {
        let seats = Arc::clone(&self.seats);
        let mut held = locked(&seats.held);
        if held.greeted >= MOST_CALLERS {
            return false;
        }
        self.leave(&mut held);
        held.greeted = held.greeted.saturating_add(1);
        self.place = CallerPlace::Greeted;
        true
    }
}

impl Drop for CallerSeat {
    fn drop(&mut self) {
        self.leave(&mut locked(&self.seats.held));
        self.seats.freed.notify_all();
    }
}
