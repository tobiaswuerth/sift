use std::ops::ControlFlow;

use sift_convert::{Control, ConvertFault, PageDrawer, control};
use sift_core::page::PageView;
use sift_proto::converting::Sent;
use sift_proto::page::PagesWanted;

use crate::plan::OpenDrawer;

const NO_PAGE_DRAWN: &str = "no page is drawn";

pub(super) struct DrawerAtHand<'a> {
    pub(super) open: &'a OpenDrawer,
    pub(super) held: Option<Box<dyn PageDrawer>>,
}

pub(super) struct DrawingHalt {
    pub(super) why: String,
}

pub(super) fn undrawn(fault: &ConvertFault) -> DrawingHalt {
    DrawingHalt { why: format!("{NO_PAGE_DRAWN}: {fault}") }
}

impl DrawerAtHand<'_> {
    pub(super) fn take(&mut self) -> Result<Box<dyn PageDrawer>, DrawingHalt> {
        self.held.take().map_or_else(|| (self.open)(), Ok).map_err(|fault| undrawn(&fault))
    }

    pub(super) fn prove(&mut self, drawn: &str, longest: u16) -> Result<(), DrawingHalt> {
        let Control { name, bytes } = control(drawn);
        let drawer = self.take()?;
        let wanted = PagesWanted { within: String::new(), pages: vec![PageView::whole(1)], longest };
        let mut seen = Ok(());
        let ended = drawer.draw(name, &Sent::Bytes(bytes.to_vec()), &wanted, &mut |_, page| {
            seen = page.map(drop);
            ControlFlow::Continue(())
        });
        ended.and(seen).map_err(|fault| undrawn(&fault))?;
        self.held = Some(drawer);
        Ok(())
    }
}
