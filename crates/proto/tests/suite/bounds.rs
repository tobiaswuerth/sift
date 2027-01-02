use std::fmt::Debug;

use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_core::wire::Damaged;
use sift_proto::agent::{
    AgentHeld, AgentSign, AgentTold, CloseAnswer, DeviceFacts, HostingStands, HostingTold, MachineState, ModelLoading,
};
use sift_proto::asks::{EngineAsk, PackageAt, WorkWaits};
use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelAnswer, ModelCall, OutlinedRegion};
use sift_proto::wired::Wired;
use sift_proto::worker::{
    CallAt, LoadAt, ModelFacts, ModelForm, ModelKind, ModelLoad, PictureWindow, WorkerNews, WorkerOrder, WorkerSign,
};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn assert_taken<M: Wired + PartialEq + Debug>(message: &M) {
    assert_eq!(M::decode(&message.encode()).as_ref(), Ok(message));
}

fn assert_refused<M: Wired + PartialEq + Debug>(message: &M) {
    assert_eq!(M::decode(&message.encode()), Err(Damaged));
}

const fn call(work: CallWork) -> WorkerOrder {
    WorkerOrder::Call(ModelCall { head: CallHead { id: 1, model: 2, search: false }, work })
}

const fn answered(work: AnswerWork) -> WorkerNews {
    WorkerNews::Answer(ModelAnswer { id: 1, micros: 2, work })
}

fn region(label: usize, text: usize) -> OutlinedRegion {
    OutlinedRegion { label: "l".repeat(label), corners: [1.0; 8], text: "t".repeat(text), owed: None }
}

fn load(package: usize, form: ModelForm) -> WorkerOrder {
    let load = ModelLoad { model: 1, kind: ModelKind::Layout, package: "p".repeat(package), form, size: 1 };
    WorkerOrder::Load(load)
}

fn facts(sizes: usize) -> ModelFacts {
    ModelFacts {
        package: ContentHash::of(b"model"),
        width: 1,
        lengths: sift_proto::lengths::RowLengths::every(1),
        most_rows: 1,
        sizes: vec![1; sizes],
        window: PictureWindow::default(),
        apart: false,
    }
}

#[test]
fn as_many_rows_and_tokens_as_a_call_may_hold_are_taken_and_one_more_is_refused() {
    assert_taken(&call(CallWork::Encode { rows: vec![Vec::new(); 65_536] }));
    assert_refused(&call(CallWork::Encode { rows: vec![Vec::new(); 65_537] }));
    assert_taken(&call(CallWork::Rank { pairs: vec![vec![1; 65_536]] }));
    assert_refused(&call(CallWork::Rank { pairs: vec![vec![1; 65_537]] }));
}

#[test]
fn as_many_regions_as_a_page_and_pages_as_an_answer_may_hold_are_taken_and_one_more_is_refused() {
    let outlined = |pages: usize, regions: usize| {
        answered(AnswerWork::Outlined { pages: vec![vec![region(0, 0); regions]; pages] })
    };
    assert_taken(&outlined(64, 1));
    assert_refused(&outlined(65, 0));
    assert_taken(&outlined(1, 4_096));
    assert_refused(&outlined(1, 4_097));
}

#[test]
fn a_region_names_a_label_and_a_text_so_long_and_corners_that_are_numbers() {
    let one = |region: OutlinedRegion| answered(AnswerWork::Outlined { pages: vec![vec![region]] });
    assert_taken(&one(region(64, 262_144)));
    assert_refused(&one(region(65, 0)));
    assert_refused(&one(region(0, 262_145)));
    for odd in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut corners = [1.0; 8];
        corners[5] = odd;
        assert_refused(&one(OutlinedRegion { corners, ..region(1, 1) }));
    }
}

#[test]
fn a_region_with_other_than_eight_corner_numbers_is_refused() {
    let bytes = answered(AnswerWork::Outlined { pages: vec![vec![region(1, 1)]] }).encode();
    let count = bytes.iter().position(|byte| *byte == 8);
    for other in [7_u8, 9] {
        let mut odd = bytes.clone();
        if let Some(byte) = count.and_then(|at| odd.get_mut(at)) {
            *byte = other;
        }
        assert_eq!(WorkerNews::decode(&odd), Err(Damaged), "{other}");
    }
}

fn prepared() -> ModelForm {
    ModelForm::Prepared { folder: "f".to_owned(), device: "d".to_owned() }
}

#[test]
fn a_path_of_a_package_or_an_engine_is_taken_up_to_4096_bytes() {
    let engine = |length: usize| ModelForm::Engine { folder: "f".repeat(length) };
    assert_taken(&load(4_096, engine(4_096)));
    assert_refused(&load(4_097, prepared()));
    assert_refused(&load(1, engine(4_097)));
    let kept =
        |length: usize, named: usize| ModelForm::Prepared { folder: "f".repeat(length), device: "d".repeat(named) };
    assert_taken(&load(1, kept(4_096, 4_096)));
    assert_refused(&load(1, kept(4_097, 1)));
    assert_refused(&load(1, kept(1, 4_097)));
    let uses = |length: usize| {
        let package = PackageAt { hash: ContentHash::of(b"p"), kind: ModelKind::Lines, folder: "f".repeat(length) };
        EngineAsk::Uses { model: 1, beside: Some(package.clone()), package }
    };
    assert_taken(&uses(4_096));
    assert_refused(&uses(4_097));
}

#[test]
fn a_loaded_model_admits_at_most_16_call_sizes() {
    let loaded = |sizes| WorkerNews::Loaded { model: 1, facts: facts(sizes), micros: 1 };
    assert_taken(&loaded(16));
    assert_refused(&loaded(17));
    let told = |sizes| AgentTold::Facts { model: 1, facts: facts(sizes), size: 1, ahead: 1 };
    assert_taken(&told(16));
    assert_refused(&told(17));
}

#[test]
fn a_sign_names_at_most_64_loads_and_64_calls() {
    let worker = |loading: usize, running: usize| {
        WorkerNews::Sign(WorkerSign {
            loading: vec![LoadAt { model: 1, step: 1, steps: 2, prepares: false }; loading],
            running: vec![CallAt { id: 1, done: 1 }; running],
        })
    };
    assert_taken(&worker(64, 64));
    assert_refused(&worker(65, 0));
    assert_refused(&worker(0, 65));
    let agent = |calls: usize, loading: usize| {
        AgentTold::Sign(AgentSign {
            calls: vec![CallAt { id: 1, done: 1 }; calls],
            loading: vec![ModelLoading { model: 1, step: 1, steps: 2, spent_ms: 3, usual_ms: 4 }; loading],
        })
    };
    assert_taken(&agent(64, 64));
    assert_refused(&agent(65, 0));
    assert_refused(&agent(0, 65));
}

#[test]
fn a_greeting_of_an_engine_and_its_search_are_bounded() {
    let join = |token: usize, engine: usize| EngineAsk::Join {
        version: 12,
        token: "t".repeat(token),
        engine: "e".repeat(engine),
    };
    assert_taken(&join(1_024, 1_024));
    assert_refused(&join(1_025, 0));
    assert_refused(&join(0, 1_025));
    assert_taken(&EngineAsk::Sought { models: vec![1; 16] });
    assert_refused(&EngineAsk::Sought { models: vec![1; 17] });
}

fn device(name: usize) -> DeviceFacts {
    DeviceFacts { card: None, name: "n".repeat(name), total: 1, free: Some(1) }
}

fn hosting(why: usize) -> HostingTold {
    HostingTold {
        package: ContentHash::of(b"p"),
        card: None,
        stands: HostingStands::In,
        size: 1,
        bytes: 1,
        why: "w".repeat(why),
    }
}

const fn state(devices: Vec<DeviceFacts>, hostings: Vec<HostingTold>) -> AgentTold {
    AgentTold::State(MachineState { devices, hostings })
}

fn assert_longer_name_refused<M: Wired + PartialEq + Debug>(at_bound: &M, letter: u8) -> Tested {
    let mut bytes = at_bound.encode();
    let written = [vec![0x80, 0x08], vec![letter; 1_024]].concat();
    let place = bytes.windows(written.len()).position(|window| window == written).ok_or("no text at the bound")?;
    bytes.splice(place..place.saturating_add(2), [0x81, 0x08, letter]);
    assert_eq!(M::decode(&bytes), Err(Damaged), "{at_bound:?}");
    Ok(())
}

#[test]
fn a_state_tells_at_most_64_devices_and_1024_hostings_with_names_up_to_1024_bytes() -> Tested {
    assert_taken(&state(vec![device(1_024); 64], vec![hosting(1_024); 1_024]));
    assert_refused(&state(vec![device(0); 65], Vec::new()));
    assert_refused(&state(Vec::new(), vec![hosting(0); 1_025]));
    assert_longer_name_refused(&state(vec![device(1_024)], Vec::new()), b'n')?;
    assert_longer_name_refused(&state(Vec::new(), vec![hosting(1_024)]), b'w')?;
    assert_taken(&AgentTold::Joined { version: 1, devices: vec![device(1); 64] });
    assert_refused(&AgentTold::Joined { version: 1, devices: vec![device(1); 65] });
    Ok(())
}

#[test]
fn an_answer_to_a_close_holds_a_state_within_the_bounds_of_a_state() {
    let closing = |devices: usize, hostings: usize| {
        let state = MachineState { devices: vec![device(1); devices], hostings: vec![hosting(1); hostings] };
        CloseAnswer::Held(AgentHeld { state, engines: u64::MAX, calls: u64::MAX })
    };
    assert_taken(&closing(64, 1_024));
    assert_refused(&closing(65, 0));
    assert_refused(&closing(0, 1_025));
}

fn news_of(reason: &str) -> [WorkerNews; 2] {
    let reason = || reason.to_owned();
    [WorkerNews::Failed { call: 1, model: 2, reason: reason() }, WorkerNews::Refused { call: 1, reason: reason() }]
}

fn told_of(reason: &str) -> [AgentTold; 4] {
    let reason = || reason.to_owned();
    [
        AgentTold::Failed { call: 1, model: 2, reason: reason() },
        AgentTold::Refused { call: 1, reason: reason() },
        AgentTold::NotNow { call: 1, reason: reason() },
        AgentTold::Unable { call: 1, model: 2, reason: reason() },
    ]
}

#[test]
fn a_reason_told_is_taken_up_to_1024_bytes() -> Tested {
    let at_bound = "r".repeat(1_024);
    for message in &news_of(&at_bound) {
        assert_taken(message);
        assert_longer_name_refused(message, b'r')?;
    }
    for message in &told_of(&at_bound) {
        assert_taken(message);
        assert_longer_name_refused(message, b'r')?;
    }
    Ok(())
}

fn assert_read_as<M: Wired + PartialEq + Debug>(written: &M, read: &M) {
    assert_eq!(M::decode(&written.encode()).as_ref(), Ok(read));
}

fn long_reasons() -> [(String, String); 4] {
    [
        ("r".repeat(5_000), "r".repeat(1_024)),
        ("\u{fc}".repeat(3_000), "\u{fc}".repeat(512)),
        ("\u{4e2d}".repeat(2_000), "\u{4e2d}".repeat(341)),
        (format!("a{}", "\u{1f600}".repeat(900)), format!("a{}", "\u{1f600}".repeat(255))),
    ]
}

#[test]
fn a_reason_of_several_kibibytes_is_written_clipped_at_a_letter_and_read_back() {
    for (long, clipped) in long_reasons() {
        for (written, read) in news_of(&long).iter().zip(&news_of(&clipped)) {
            assert_read_as(written, read);
        }
        for (written, read) in told_of(&long).iter().zip(&told_of(&clipped)) {
            assert_read_as(written, read);
        }
    }
}

#[test]
fn a_hosting_s_why_and_a_device_s_name_are_written_clipped_at_a_letter_and_read_back() {
    for (long, clipped) in long_reasons() {
        let named = |name: &str| DeviceFacts { name: name.to_owned(), ..device(0) };
        let told = |why: &str| HostingTold { why: why.to_owned(), ..hosting(0) };
        assert_read_as(
            &state(vec![named(&long)], vec![told(&long)]),
            &state(vec![named(&clipped)], vec![told(&clipped)]),
        );
        assert_read_as(
            &AgentTold::Joined { version: 1, devices: vec![named(&long)] },
            &AgentTold::Joined { version: 1, devices: vec![named(&clipped)] },
        );
    }
}

#[test]
fn an_unable_cut_short_anywhere_after_the_call_s_number_is_damaged() {
    let told = AgentTold::Unable { call: 9, model: 300, reason: "no".to_owned() };
    assert_taken(&told);
    let bytes = told.encode();
    for cut in 2..bytes.len() {
        assert_eq!(AgentTold::decode(bytes.get(..cut).unwrap_or_default()), Err(Damaged), "cut at {cut}");
    }
}

#[test]
fn a_waiting_of_an_engine_holds_worths_that_are_finite_and_not_below_zero() {
    let waits = |worth: f64, head: f64| EngineAsk::Waits(WorkWaits { model: 1, units: 2, worth, head, waited_ms: 3 });
    assert_taken(&waits(0.0, f64::MAX));
    for odd in [-1.0, f64::NAN, f64::INFINITY, -f64::MIN_POSITIVE] {
        assert_refused(&waits(odd, 1.0));
        assert_refused(&waits(1.0, odd));
    }
}

fn differing(one: &[u8], other: &[u8]) -> Option<usize> {
    one.iter().zip(other).position(|(left, right)| left != right)
}

fn assert_flag_refused<M: Wired + PartialEq + Debug>(clear: &M, set: &M) -> Tested {
    let (mut odd, changed) = (clear.encode(), set.encode());
    let place = differing(&odd, &changed).ok_or("the flag changes no byte")?;
    *odd.get_mut(place).ok_or("the byte")? = 2;
    assert_eq!(M::decode(&odd), Err(Damaged), "{clear:?}");
    Ok(())
}

#[test]
fn a_flag_that_is_neither_set_nor_clear_is_refused() -> Tested {
    let searched = |search| {
        let head = CallHead { id: 1, model: 2, search };
        WorkerOrder::Call(ModelCall { head, work: CallWork::Describe { crops: Vec::new() } })
    };
    assert_flag_refused(&searched(false), &searched(true))?;
    assert_flag_refused(&EngineAsk::Works { busy: false }, &EngineAsk::Works { busy: true })?;
    let outline = |lines| call(CallWork::Outline { pages: Vec::new(), lines });
    assert_flag_refused(&outline(None), &outline(Some(0)))?;
    let owed = |owed| answered(AnswerWork::Outlined { pages: vec![vec![OutlinedRegion { owed, ..region(1, 1) }]] });
    assert_flag_refused(&owed(None), &owed(Some(sift_core::page::DecoderTask::Text)))?;
    let carded = |card| {
        AgentTold::State(MachineState { devices: vec![DeviceFacts { card, ..device(1) }], hostings: Vec::new() })
    };
    assert_flag_refused(&carded(None), &carded(Some(0)))?;
    let beside = |beside| {
        let package = PackageAt { hash: ContentHash::of(b"p"), kind: ModelKind::Layout, folder: String::new() };
        EngineAsk::Uses { model: 1, package, beside }
    };
    let companion = PackageAt { hash: ContentHash::of(b"q"), kind: ModelKind::Lines, folder: String::new() };
    assert_flag_refused(&beside(None), &beside(Some(companion)))
}

fn assert_code_refused<M: Wired + PartialEq + Debug>(one: &M, other: &M, code: u8) -> Tested {
    let (mut odd, changed) = (one.encode(), other.encode());
    let place = differing(&odd, &changed).ok_or("the values change no byte")?;
    *odd.get_mut(place).ok_or("the byte")? = code;
    assert_eq!(M::decode(&odd), Err(Damaged), "{one:?} with {code}");
    Ok(())
}

#[test]
fn a_byte_that_names_no_kind_form_task_end_or_standing_is_refused() -> Tested {
    let kinded = |kind| {
        let load = ModelLoad { model: 1, kind, package: "p".to_owned(), form: prepared(), size: 1 };
        WorkerOrder::Load(load)
    };
    assert_code_refused(&kinded(ModelKind::Embedding), &kinded(ModelKind::Ranking), 6)?;
    let formed = |form| load(1, form);
    assert_code_refused(&formed(prepared()), &formed(ModelForm::Engine { folder: String::new() }), 3)?;
    let ended = |end| {
        answered(AnswerWork::Written { texts: vec![sift_proto::reading::PageText { text: "a".to_owned(), end }] })
    };
    assert_code_refused(&ended(PageEnd::Whole), &ended(PageEnd::AtBound), 3)?;
    let standing = |stands| {
        let hosting = HostingTold { stands, ..hosting(1) };
        AgentTold::State(MachineState { devices: Vec::new(), hostings: vec![hosting] })
    };
    assert_code_refused(&standing(HostingStands::Out), &standing(HostingStands::Loading), 6)
}

#[test]
fn a_decoder_task_of_no_kind_or_a_work_or_answer_of_no_kind_is_refused() -> Tested {
    let read = |task| {
        let picture = sift_proto::page::Picture::new(1, 1, vec![0; 3])?;
        Ok::<_, Damaged>(call(CallWork::Read { crops: vec![sift_proto::calls::CropAsked { task, picture }] }))
    };
    let (text, table) = (read(sift_core::page::DecoderTask::Text)?, read(sift_core::page::DecoderTask::Table)?);
    assert_code_refused(&text, &table, 5)?;
    let empty = call(CallWork::Read { crops: Vec::new() });
    let described = call(CallWork::Describe { crops: Vec::new() });
    assert_code_refused(&empty, &described, 5)?;
    let vectors = answered(AnswerWork::Vectors { width: 0, values: Vec::new() });
    let scores = answered(AnswerWork::Scores { values: Vec::new() });
    assert_code_refused(&vectors, &scores, 4)
}

#[test]
fn a_count_announced_beyond_the_bytes_is_refused_without_taking_memory_for_it() {
    let forever = [0xff_u8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
    let rows = [vec![44, 1, 2, 0, 0], forever.to_vec()].concat();
    assert_eq!(WorkerOrder::decode(&rows), Err(Damaged));
    for answer in [0_u8, 1] {
        let width = if answer == 0 { vec![3] } else { Vec::new() };
        let news = [vec![64, 1, 2, answer], width, forever.to_vec()].concat();
        assert_eq!(WorkerNews::decode(&news), Err(Damaged), "answer {answer}");
    }
}
