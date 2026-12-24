use std::ops::ControlFlow;

use sift_convert::{ConvertFault, PageDrawer};
use sift_core::page::PageView;
use sift_proto::message::Sent;
use sift_proto::page::PagesWanted;

use super::halt::ReadingHalt;
use crate::plan::OpenDrawer;

const NO_PAGE_DRAWN: &str = "no page is drawn";
const CONTROL_NAME: &str = "control.bmp";
const CONTROL_PICTURE: [u8; 58] = [
    b'B', b'M', 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 4,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 127, 127, 127, 0,
];

pub(super) struct DrawerAtHand<'a> {
    pub(super) open: &'a OpenDrawer,
    pub(super) held: Option<Box<dyn PageDrawer>>,
}

pub(super) fn undrawn(fault: &ConvertFault) -> ReadingHalt {
    ReadingHalt::Said(format!("{NO_PAGE_DRAWN}: {fault}"))
}

impl DrawerAtHand<'_> {
    pub(super) fn take(&mut self) -> Result<Box<dyn PageDrawer>, ReadingHalt> {
        self.held.take().map_or_else(|| (self.open)(), Ok).map_err(|fault| undrawn(&fault))
    }

    pub(super) fn prove(&mut self, longest: u16) -> Result<(), ReadingHalt> {
        let drawer = self.take()?;
        let wanted = PagesWanted { within: String::new(), pages: vec![PageView::whole(1)], longest };
        let mut seen = Ok(());
        let ended = drawer.draw(CONTROL_NAME, &Sent::Bytes(CONTROL_PICTURE.to_vec()), &wanted, &mut |_, page| {
            seen = page.map(drop);
            ControlFlow::Continue(())
        });
        ended.and(seen).map_err(|fault| undrawn(&fault))?;
        self.held = Some(drawer);
        Ok(())
    }
}
