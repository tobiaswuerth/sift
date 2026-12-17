use std::net::TcpStream;

use sift_core::hash::ContentHash;
use sift_proto::message::{Call, Message};
use sift_proto::stream::{receive, send};
use sift_testkit::encoder::Fake;
use sift_testkit::worker::Serving;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asked(stream: &mut TcpStream, message: &Message) -> Result<Option<Message>, std::io::Error> {
    send(stream, message)?;
    receive(stream)
}

#[test]
fn a_fake_worker_greets_with_its_model_encodes_and_refuses_what_it_does_not_do() -> Tested {
    let front = ContentHash::of(b"front");
    let served = Serving::start(front, "right", "m")?;
    let mut stream = TcpStream::connect(&served.address)?;
    let wrong = asked(&mut stream, &Message::Hello { version: 1, token: "wrong".to_owned() })?;
    assert!(
        matches!(wrong, Some(Message::Failed { id: 0, ref reason }) if reason.contains("token is wrong")),
        "{wrong:?}"
    );
    let right = asked(&mut stream, &Message::Hello { version: 1, token: "right".to_owned() })?;
    let Some(Message::Ready(model)) = right else { return Err(format!("{right:?}").into()) };
    assert_eq!((model.front, model.device.as_str()), (front, "cpu"));
    let call = Call { id: 7, urgent: false, budget_ms: 1000 };
    let vectors = asked(&mut stream, &Message::Encode { call, rows: vec![vec![1, 2], vec![3]] })?;
    let Some(Message::Vectors { id, width, values }) = vectors else { return Err(format!("{vectors:?}").into()) };
    assert_eq!((id, width, values.len()), (7, model.width, 2 * usize::try_from(model.width)?));
    let ranked = asked(&mut stream, &Message::Rank { call, pairs: vec![vec![1]] })?;
    assert!(
        matches!(ranked, Some(Message::Failed { id: 0, ref reason }) if reason == "this worker only encodes"),
        "{ranked:?}"
    );
    send(&mut stream, &Message::Bye)?;
    assert_eq!(receive(&mut stream)?, None);
    Ok(())
}

#[test]
fn a_worker_given_a_failing_fake_answers_an_encode_with_the_failure() -> Tested {
    let front = ContentHash::of(b"front");
    let served = Serving::with(front, "right", Fake::new("m").failing_from(0))?;
    let mut stream = TcpStream::connect(&served.address)?;
    asked(&mut stream, &Message::Hello { version: 1, token: "right".to_owned() })?;
    let call = Call { id: 3, urgent: false, budget_ms: 1000 };
    let failed = asked(&mut stream, &Message::Encode { call, rows: vec![vec![1]] })?;
    assert!(
        matches!(failed, Some(Message::Failed { id: 3, ref reason }) if reason.contains("told to fail")),
        "{failed:?}"
    );
    Ok(())
}
