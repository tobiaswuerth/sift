use std::io::Read;
use std::net::{TcpListener, TcpStream};

use sift_core::hash::ContentHash;
use sift_proto::inside::ReadTerms;
use sift_proto::message::{Message, Sent, Ticket};
use sift_proto::readout::Readout;
use sift_proto::stream::{receive, send};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::vouched::{hang_up_on, joined};
use sift_testkit::worker::Serving;
use sift_tls::duplex::TlsLink;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asked(stream: &mut TlsLink, message: &Message) -> Result<Option<Message>, std::io::Error> {
    send(stream, message)?;
    receive(stream)
}

#[test]
fn a_fake_worker_greets_with_its_model_encodes_and_refuses_what_it_does_not_do() -> Tested {
    let front = ContentHash::of(b"front");
    let served = Serving::start(front, "right", "m")?;
    let mut stream = joined(&served.address)?;
    let wrong = asked(&mut stream, &Message::Hello { version: 1, token: "wrong".to_owned(), allowance: None })?;
    assert!(
        matches!(wrong, Some(Message::Failed { id: 0, ref reason }) if reason.contains("token is wrong")),
        "{wrong:?}"
    );
    let right = asked(&mut stream, &Message::Hello { version: 1, token: "right".to_owned(), allowance: None })?;
    let Some(Message::Ready(model)) = right else { return Err(format!("{right:?}").into()) };
    assert_eq!((model.front, model.device.as_str()), (front, "cpu"));
    let call = Ticket { id: 7, urgent: false, budget_ms: 1000 };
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
fn a_fake_worker_refuses_convert_and_blocks_messages() -> Tested {
    let served = Serving::start(ContentHash::of(b"front"), "right", "m")?;
    let mut stream = joined(&served.address)?;
    asked(&mut stream, &Message::Hello { version: 1, token: "right".to_owned(), allowance: None })?;
    let call = Ticket { id: 5, urgent: false, budget_ms: 1000 };
    let converted = asked(
        &mut stream,
        &Message::Convert {
            call,
            name: "a.log".to_owned(),
            sent: Sent::Bytes(Vec::new()),
            terms: ReadTerms::default(),
        },
    )?;
    assert!(
        matches!(converted, Some(Message::Failed { id: 0, ref reason }) if reason == "this worker only encodes"),
        "{converted:?}"
    );
    let blocks = asked(&mut stream, &Message::Readouts { id: 5, readouts: Readout::whole(Vec::new()) })?;
    assert!(
        matches!(blocks, Some(Message::Failed { id: 0, ref reason }) if reason == "this worker only encodes"),
        "{blocks:?}"
    );
    Ok(())
}

#[test]
fn a_worker_given_a_failing_fake_answers_an_encode_with_the_failure() -> Tested {
    let front = ContentHash::of(b"front");
    let served = Serving::with(front, "right", Fake::with("m", Manner { failing_from: Some(0), ..Manner::default() }))?;
    let mut stream = joined(&served.address)?;
    asked(&mut stream, &Message::Hello { version: 1, token: "right".to_owned(), allowance: None })?;
    let call = Ticket { id: 3, urgent: false, budget_ms: 1000 };
    let failed = asked(&mut stream, &Message::Encode { call, rows: vec![vec![1]] })?;
    assert!(
        matches!(failed, Some(Message::Failed { id: 3, ref reason }) if reason.contains("told to fail")),
        "{failed:?}"
    );
    Ok(())
}

#[test]
fn a_worker_can_answer_on_a_listener_the_caller_already_bound() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let served = Serving::on(listener, ContentHash::of(b"front"), "right", Fake::new("m"))?;
    assert_eq!(served.address, address);
    let mut stream = joined(&served.address)?;
    let greeted = asked(&mut stream, &Message::Hello { version: 1, token: "right".to_owned(), allowance: None })?;
    let Some(Message::Ready(model)) = greeted else { return Err(format!("{greeted:?}").into()) };
    assert_eq!(model.device, "cpu");
    Ok(())
}

#[test]
fn a_cutting_worker_ends_its_first_connection_after_the_given_calls_and_answers_later_ones() -> Tested {
    let served = Serving::cutting(ContentHash::of(b"front"), "right", Fake::new("m"), 1)?;
    let call = Ticket { id: 1, urgent: false, budget_ms: 1000 };
    let encode = Message::Encode { call, rows: vec![vec![1]] };
    let mut first = joined(&served.address)?;
    asked(&mut first, &Message::Hello { version: 1, token: "right".to_owned(), allowance: None })?;
    assert!(matches!(asked(&mut first, &encode)?, Some(Message::Vectors { id: 1, .. })));
    assert_eq!(asked(&mut first, &encode)?, None);
    let mut later = joined(&served.address)?;
    asked(&mut later, &Message::Hello { version: 1, token: "right".to_owned(), allowance: None })?;
    for _ in 0..2 {
        assert!(matches!(asked(&mut later, &encode)?, Some(Message::Vectors { id: 1, .. })));
    }
    Ok(())
}

#[test]
fn the_engine_sends_no_more_calls_ahead_than_the_model_worker_holds() {
    assert_eq!(sift_encode::MOST_SENT, sift_infer::serve::QUEUED);
}

#[test]
fn a_listener_told_to_hang_up_takes_each_caller_and_lets_it_go() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    hang_up_on(listener, 2);
    for _ in 0..2 {
        assert_eq!(TcpStream::connect(address)?.read(&mut [0; 1])?, 0);
    }
    Ok(())
}
