use std::time::Duration;

use sift_agent::machine::AgentEffect;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_proto::calls::{CallWork, ModelAnswer};
use sift_proto::worker::{ModelForm, ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{CARD, Lane, Rig, Tariff, call, device, joined_with, loaded, package, vectors, waits, worker};

const MEMORY: u64 = 24_000_000_000;
const ENGINE_BYTES: u64 = 4_852_809_728;
const PROVIDER_BYTES: u64 = 1_912_602_624;
const ENGINE_SPEED: f64 = 454_000.0;
const LOW_GUESS: f64 = 284_454.0;
const HIGH_GUESS: f64 = 430_000.0;
const LOADS_IN: Duration = Duration::from_secs(4);
const PREPARES_IN: Duration = Duration::from_secs(45);
const TICK: Duration = Duration::from_secs(1);
const SYNCS: [&str; 2] = [
    include_str!("../recorded/engine_sync_by_call_then_by_quarter_second.txt"),
    include_str!("../recorded/engine_sync_by_quarter_second.txt"),
];

#[derive(Clone, Copy)]
struct Ran {
    tokens: u32,
    took: Duration,
}

fn recorded(text: &str) -> Result<Vec<Ran>, Box<dyn std::error::Error>> {
    let ran = |line: &str| {
        let (tokens, micros) = line.split_once(' ').ok_or("a line without a time")?;
        Ok(Ran { tokens: tokens.parse()?, took: Duration::from_micros(micros.parse()?) })
    };
    text.lines().map(ran).collect()
}

#[derive(Clone, Copy)]
struct Guessed {
    engine: f64,
    provider: f64,
    preparing: Duration,
}

fn provider_beside_an_engine(guessed: Guessed) -> Tariff {
    let Guessed { engine, provider, preparing } = guessed;
    Tariff(Box::new(move |_package, _device| {
        let form = |form, size, bytes, speed: f64, prepares| FormPriced {
            form,
            size,
            bytes,
            each: speed.recip(),
            load: LOADS_IN,
            preparing: prepares,
        };
        let on_engine =
            form(ModelForm::Engine { folder: "engines/1".to_owned() }, 33, ENGINE_BYTES, engine, Duration::ZERO);
        let prepared = ModelForm::Prepared { folder: "engines/rtx".to_owned(), device: "card 0".to_owned() };
        let on_provider = form(prepared, 64, PROVIDER_BYTES, provider, preparing);
        Ok(ModelPriced { forms: vec![on_engine, on_provider], withheld: None })
    }))
}

fn orders(effects: &[AgentEffect]) -> usize {
    let order = |effect: &&AgentEffect| matches!(effect, AgentEffect::Order { order, .. } if !matches!(order, WorkerOrder::Call(_)));
    effects.iter().filter(order).count()
}

fn on_its_engine(tariff: Tariff, tokens: u64) -> Rig {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(vec![device(CARD, MEMORY, MEMORY)], tariff);
    rig.uses(1, 7, &text);
    let mut begun = rig.ask(1, waits(7, tokens));
    begun.extend(rig.tick());
    let on_engine = |effect: &AgentEffect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Load(load), .. } if load.size == 33);
    assert_eq!(begun.iter().filter(|effect| on_engine(effect)).count(), 1, "{begun:?}");
    rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &text));
    rig
}

fn moved_after(sync: &[Ran], tariff: Tariff) -> Option<u64> {
    let mut left: u64 = sync.iter().map(|ran| u64::from(ran.tokens)).sum();
    let mut rig = on_its_engine(tariff, left);
    let (begun, mut ticked) = (rig.now, rig.now);
    for (id, ran) in (1..).zip(sync) {
        let rows = vec![vec![1; usize::try_from(ran.tokens).unwrap_or(0)]];
        rig.ask(1, call(id, 7, Lane::Bulk, CallWork::Encode { rows }));
        rig.pass(ran.took);
        let micros = u64::try_from(ran.took.as_micros()).unwrap_or(u64::MAX);
        let answer = ModelAnswer { id, micros, work: vectors() };
        rig.news(worker(ModelKind::Embedding, CARD), WorkerNews::Answer(answer));
        left = left.saturating_sub(u64::from(ran.tokens));
        rig.ask(1, waits(7, left));
        if rig.now.since(ticked) >= TICK {
            ticked = rig.now;
            if orders(&rig.tick()) > 0 {
                return Some(rig.now.since(begun).as_secs());
            }
        }
    }
    None
}

fn moved(guessed: Guessed) -> Result<Vec<Option<u64>>, Box<dyn std::error::Error>> {
    SYNCS.iter().map(|text| Ok(moved_after(&recorded(text)?, provider_beside_an_engine(guessed)))).collect()
}

#[test]
fn no_sync_is_moved_in_its_middle_to_a_form_whose_preparing_costs_more_than_it_gains()
-> Result<(), Box<dyn std::error::Error>> {
    for provider in [LOW_GUESS, HIGH_GUESS] {
        let guessed = Guessed { engine: ENGINE_SPEED, provider, preparing: PREPARES_IN };
        assert_eq!(moved(guessed)?, [None, None], "{provider} tokens a second");
    }
    Ok(())
}

#[test]
fn a_form_that_gains_more_than_its_preparing_costs_is_prepared_amid_a_sync() -> Result<(), Box<dyn std::error::Error>> {
    let guessed = Guessed { engine: 1e8, provider: 1e7, preparing: Duration::from_secs(10) };
    assert_eq!(moved(guessed)?, [Some(1), Some(9)]);
    Ok(())
}
