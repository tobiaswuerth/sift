use std::fmt::Debug;

use sift_core::wire::Damaged;
use sift_proto::agent::{AgentHeld, AgentTold, CloseAnswer, HostingStands, HostingTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelAnswer, ModelCall};
use sift_proto::wired::Wired;
use sift_proto::worker::{ModelForm, ModelKind, ModelLoad, WorkerNews, WorkerOrder};
use sift_testkit::seeded::Seeded;

use crate::drawn::{
    ANSWERS, ASKS, CLOSINGS, NEWS, ORDERS, TELLINGS, WORKS, answered, ask, close_answer, news, order, telling, work,
};
use crate::frames::assert_keeps_bytes;

type Tested = Result<(), Box<dyn std::error::Error>>;

const ROUNDS: u64 = 80;

fn assert_crosses_and_refuses_damage<M: Wired + PartialEq + Debug>(message: &M) {
    let bytes = message.encode();
    assert_eq!(M::decode(&bytes).as_ref(), Ok(message));
    for cut in 0..bytes.len() {
        assert_eq!(M::decode(bytes.get(..cut).unwrap_or_default()), Err(Damaged), "{message:?} cut at {cut}");
    }
    let longer = [bytes, vec![0]].concat();
    assert_eq!(M::decode(&longer), Err(Damaged), "{message:?} with a byte more");
}

#[test]
fn every_order_to_a_worker_crosses_and_is_refused_cut_short_or_with_a_byte_more() {
    let mut seeded = Seeded::new(101);
    for round in 0..ROUNDS {
        assert_crosses_and_refuses_damage(&order(&mut seeded, round % ORDERS));
    }
}

#[test]
fn every_news_of_a_worker_crosses_and_is_refused_cut_short_or_with_a_byte_more() {
    let mut seeded = Seeded::new(103);
    for round in 0..ROUNDS {
        assert_crosses_and_refuses_damage(&news(&mut seeded, round % NEWS));
    }
}

#[test]
fn every_ask_of_an_engine_crosses_and_is_refused_cut_short_or_with_a_byte_more() {
    let mut seeded = Seeded::new(107);
    for round in 0..ROUNDS {
        assert_crosses_and_refuses_damage(&ask(&mut seeded, round % ASKS));
    }
}

#[test]
fn every_telling_of_an_agent_crosses_and_is_refused_cut_short_or_with_a_byte_more() {
    let mut seeded = Seeded::new(109);
    for round in 0..ROUNDS {
        assert_crosses_and_refuses_damage(&telling(&mut seeded, round % TELLINGS));
    }
}

#[test]
fn every_answer_to_a_close_crosses_and_is_refused_cut_short_or_with_a_byte_more() {
    let mut seeded = Seeded::new(131);
    for round in 0..ROUNDS {
        assert_crosses_and_refuses_damage(&close_answer(&mut seeded, round % CLOSINGS));
    }
}

#[test]
fn an_answer_to_a_close_reads_what_an_agent_tells_an_engine_and_an_engine_reads_no_answer_to_a_close() {
    let refused = AgentTold::Refused { call: 0, reason: "not yours".to_owned() };
    assert_eq!(CloseAnswer::decode(&refused.encode()), Ok(CloseAnswer::Told(refused)));
    assert_eq!(AgentTold::decode(&CloseAnswer::Held(AgentHeld::default()).encode()), Err(Damaged));
}

#[test]
fn every_work_and_every_answer_crosses_inside_a_call_and_an_answer() {
    let mut seeded = Seeded::new(113);
    for round in 0..ROUNDS {
        let head = CallHead { id: seeded.draw(), model: 4, search: round % 2 == 0 };
        let call = ModelCall { head, work: work(&mut seeded, round % WORKS) };
        assert_crosses_and_refuses_damage(&WorkerOrder::Call(call));
        let answer = ModelAnswer { id: seeded.draw(), micros: 5, work: answered(&mut seeded, round % ANSWERS) };
        assert_crosses_and_refuses_damage(&AgentTold::Answer(answer));
    }
}

#[test]
fn a_message_of_no_known_kind_or_none_at_all_is_refused_in_every_conversation() {
    let unknown = [0_u8, 13, 20, 30, 40, 48, 60, 71, 255];
    for tag in unknown {
        assert_eq!(WorkerOrder::decode(&[tag]), Err(Damaged), "order {tag}");
        assert_eq!(WorkerNews::decode(&[tag]), Err(Damaged), "news {tag}");
        assert_eq!(EngineAsk::decode(&[tag]), Err(Damaged), "ask {tag}");
        assert_eq!(AgentTold::decode(&[tag]), Err(Damaged), "told {tag}");
    }
    assert_eq!(WorkerOrder::decode(&[]), Err(Damaged));
    assert_eq!(WorkerNews::decode(&[]), Err(Damaged));
    assert_eq!(EngineAsk::decode(&[]), Err(Damaged));
    assert_eq!(AgentTold::decode(&[]), Err(Damaged));
    let last = [8, 9, 10].map(|tag| EngineAsk::decode(&[tag]));
    assert_eq!(last, [Ok(EngineAsk::Status), Ok(EngineAsk::Bye), Ok(EngineAsk::End)]);
    assert_eq!(WorkerOrder::decode(&[46]), Ok(WorkerOrder::Bye));
}

fn orders() -> Vec<(&'static str, WorkerOrder)> {
    let load = ModelLoad {
        model: 1,
        kind: ModelKind::Reading,
        package: "made-up/reader".to_owned(),
        form: ModelForm::Graph { threads: 4 },
        size: 8,
    };
    let call = ModelCall {
        head: CallHead { id: 9, model: 1, search: true },
        work: CallWork::Encode { rows: vec![vec![1, 300], Vec::new()] },
    };
    vec![
        ("hello", WorkerOrder::Hello { version: 12 }),
        ("load", WorkerOrder::Load(load)),
        ("unload", WorkerOrder::Unload { model: 1 }),
        ("call", WorkerOrder::Call(call)),
        ("grant", WorkerOrder::Grant { model: 1, bytes: 300 }),
        ("turn", WorkerOrder::Turn { model: 1 }),
        ("bye", WorkerOrder::Bye),
    ]
}

fn reports() -> Vec<(&'static str, WorkerNews)> {
    let answer = ModelAnswer { id: 9, micros: 70, work: AnswerWork::Scores { values: vec![0.25] } };
    vec![
        ("greeted", WorkerNews::Greeted { version: 12 }),
        ("answer", WorkerNews::Answer(answer)),
        ("more", WorkerNews::More { model: 1, bytes: 300 }),
        ("failed", WorkerNews::Failed { call: 9, model: 1, reason: "no".to_owned() }),
        ("refused", WorkerNews::Refused { call: 9, reason: "no".to_owned() }),
        ("waits", WorkerNews::Waits { model: 1 }),
        ("turned", WorkerNews::Turned { model: 1, micros: 70, waits: true }),
    ]
}

fn state() -> MachineState {
    let hosting = HostingTold {
        package: sift_core::hash::ContentHash::of(b"reader"),
        card: Some(0),
        stands: HostingStands::Leaving,
        size: 8,
        bytes: 300,
        why: "no".to_owned(),
    };
    MachineState { devices: Vec::new(), hostings: vec![hosting] }
}

#[test]
fn each_conversation_keeps_its_bytes() -> Tested {
    let asks = vec![
        ("withdraw", EngineAsk::Withdraw { id: 9 }),
        ("sought", EngineAsk::Sought { models: vec![1, 300] }),
        ("works", EngineAsk::Works { busy: true }),
        ("end", EngineAsk::End),
        ("renew", EngineAsk::Renew { model: 300 }),
        ("close", EngineAsk::Close { token: "made-up".to_owned() }),
    ];
    let told = vec![
        ("state", AgentTold::State(state())),
        ("refused", AgentTold::Refused { call: 9, reason: "no".to_owned() }),
        ("not_now", AgentTold::NotNow { call: 9, reason: "no".to_owned() }),
        ("crowded", AgentTold::Crowded { call: 9 }),
        ("unable", AgentTold::Unable { call: 9, model: 1, reason: "no".to_owned() }),
    ];
    assert_keeps_bytes(&orders(), "orders.txt")?;
    assert_keeps_bytes(&reports(), "news.txt")?;
    assert_keeps_bytes(&asks, "asks.txt")?;
    assert_keeps_bytes(&told, "told.txt")?;
    let closing = vec![("held", CloseAnswer::Held(AgentHeld { state: state(), engines: 2, calls: 300 }))];
    assert_keeps_bytes(&closing, "closing.txt")?;
    Ok(())
}

fn assert_read_or_refused_and_stable<M: Wired + PartialEq + Debug>(body: &[u8]) -> bool {
    let first = M::decode(body);
    let again = first.as_ref().map_err(|damaged| *damaged).and_then(|message| M::decode(&message.encode()));
    assert_eq!(again.map(|message| message.encode()), first.as_ref().map(Wired::encode).map_err(|damaged| *damaged));
    first.is_ok()
}

fn altered(seeded: &mut Seeded, mut body: Vec<u8>) -> Vec<u8> {
    let place = seeded.below(u64::try_from(body.len()).unwrap_or(1));
    if let Some(byte) = body.get_mut(usize::try_from(place).unwrap_or(0)) {
        *byte ^= 1_u8.checked_shl(u32::try_from(seeded.below(8)).unwrap_or(0)).unwrap_or(0);
    }
    body
}

#[test]
fn hostile_bodies_of_every_conversation_are_read_or_refused_and_what_is_read_encodes_stably() {
    let mut seeded = Seeded::new(127);
    let mut read = 0_u64;
    for round in 0..ROUNDS * 20 {
        let ordered = order(&mut seeded, round % ORDERS).encode();
        read += u64::from(assert_read_or_refused_and_stable::<WorkerOrder>(&altered(&mut seeded, ordered)));
        let reported = news(&mut seeded, round % NEWS).encode();
        read += u64::from(assert_read_or_refused_and_stable::<WorkerNews>(&altered(&mut seeded, reported)));
        let asked = ask(&mut seeded, round % ASKS).encode();
        read += u64::from(assert_read_or_refused_and_stable::<EngineAsk>(&altered(&mut seeded, asked)));
        let told = telling(&mut seeded, round % TELLINGS).encode();
        read += u64::from(assert_read_or_refused_and_stable::<AgentTold>(&altered(&mut seeded, told)));
        let closing = close_answer(&mut seeded, round % CLOSINGS).encode();
        read += u64::from(assert_read_or_refused_and_stable::<CloseAnswer>(&altered(&mut seeded, closing)));
    }
    let bodies = ROUNDS * 20 * 5;
    assert!((bodies / 10..bodies).contains(&read), "{read} of {bodies} were read");
}
