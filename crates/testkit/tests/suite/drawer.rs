use std::ops::ControlFlow;
use std::sync::Arc;

use sift_core::page::PageView;
use sift_proto::converting::Sent;
use sift_proto::page::PagesWanted;
use sift_testkit::drawer::{DrawLot, DrawerFake, drawers, late};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_fake_drawer_that_was_ended_draws_nothing_more() -> Tested {
    let fake = Arc::new(DrawerFake::default());
    fake.page("quay.pdf", 1, DrawLot::StopsOnce(late()));
    let drawer = (drawers(&fake, 1, 1).open)()?;
    let wanted = PagesWanted { within: String::new(), pages: [1].map(PageView::whole).to_vec(), longest: 1540 };
    let draw = || {
        let mut given = Vec::new();
        let ended = drawer.draw("quay.pdf", &Sent::Bytes(Vec::new()), &wanted, &mut |view, _| {
            given.push(view.page);
            ControlFlow::Continue(())
        });
        (ended.map_err(|fault| fault.to_string()), given)
    };
    let expected = [late().to_string(), "the fake drawer was used after its end".to_owned()];
    assert_eq!([draw(), draw()], expected.map(|why| (Err(why), Vec::new())));
    Ok(())
}
