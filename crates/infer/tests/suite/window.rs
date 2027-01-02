use sift_infer::work::window::{MOST_PICTURES_HELD, PicturesTaken, window_of};
use sift_proto::worker::{ModelForm, PictureWindow};

use crate::talk::graph_form;
use crate::worker::BYTES_AHEAD;

#[test]
fn what_a_model_takes_ahead_follows_where_it_runs_and_what_it_seats_and_never_passes_what_a_worker_holds() {
    let (engine, graph) = (ModelForm::Engine { folder: "engine".to_owned() }, graph_form());
    let forms = [&engine, &ModelForm::Prepared { folder: String::new(), device: String::new() }, &graph];
    let calls = |form, taken| {
        let PictureWindow { calls, bytes } = window_of(form, taken);
        assert_eq!(bytes, BYTES_AHEAD);
        calls
    };
    assert_eq!(forms.map(|form| calls(form, PicturesTaken::Pages)), [16, 16, 2]);
    for (seats, ahead) in [(1, 2), (16, 32), (128, 256), (129, 256), (u32::MAX, 256)] {
        assert_eq!(forms.map(|form| calls(form, PicturesTaken::Crops { seats })), [ahead; 3]);
    }
    assert_eq!(MOST_PICTURES_HELD, 256);
}
