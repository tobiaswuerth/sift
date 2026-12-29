use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

use crate::drawing_news::PageWindow;
use crate::reader_mailbox::ReaderMailbox;

const DRAWER_LOOK: Duration = Duration::from_mins(1);

#[derive(Default)]
struct WindowsOrdered {
    windows: VecDeque<PageWindow>,
    idle_drawers: usize,
    closed: bool,
}

pub(crate) struct DrawingDesk {
    ordered: Mutex<WindowsOrdered>,
    changed: Condvar,
    reader: Arc<ReaderMailbox>,
}

impl DrawingDesk {
    pub(crate) fn beside(reader: &Arc<ReaderMailbox>) -> Self {
        Self { ordered: Mutex::default(), changed: Condvar::new(), reader: Arc::clone(reader) }
    }

    pub(crate) fn order(&self, window: PageWindow) {
        locked(&self.ordered).windows.push_back(window);
        self.changed.notify_all();
    }

    pub(crate) fn a_drawer_waits(&self) -> bool {
        let ordered = locked(&self.ordered);
        ordered.idle_drawers > ordered.windows.len()
    }

    pub(crate) fn window(&self) -> Option<PageWindow> {
        let mut ordered = locked(&self.ordered);
        ordered.idle_drawers = ordered.idle_drawers.saturating_add(1);
        self.reader.ring();
        let idle = |desk: &mut WindowsOrdered| desk.windows.is_empty() && !desk.closed;
        while idle(&mut ordered) {
            ordered = awaited(&self.changed, ordered, DRAWER_LOOK, idle);
        }
        ordered.idle_drawers = ordered.idle_drawers.saturating_sub(1);
        if ordered.closed { None } else { ordered.windows.pop_front() }
    }

    pub(crate) fn close(&self) {
        locked(&self.ordered).closed = true;
        self.changed.notify_all();
    }
}
