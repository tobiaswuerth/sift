use std::path::PathBuf;

use sift_engine::config::WorkerAt;
use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_model::gpu::{Gpu, gigabytes};
use sift_model::supplied::CPU_SPEED;

use crate::arguments::Hardware;
use crate::models::{RemoteRun, vouched, worker_at};
use crate::setup::console::Console;
use crate::setup::plan::Findings;
use crate::setup::siting::{ModelRuns, Siting};

const WHAT_RUNS: &str = "What runs the models?";
const KEEP: &str = "keep";
const THE_STORE: &str = "this machine's store";
const WORKERS: &str = "  On the other machine one sift-model runs each model, at an address with a token of its own.";
const ASKED_CERTIFICATE: &str = "  The certificate that vouches for it, a PEM file";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModelHost {
    Gpu,
    Processor,
    Worker,
}

struct HostOffer {
    host: ModelHost,
    shown: String,
}

impl ModelHost {
    const fn words(self) -> &'static [&'static str] {
        match self {
            Self::Gpu => &["gpu"],
            Self::Processor => &["processor", "cpu"],
            Self::Worker => &["worker"],
        }
    }
}

const fn named(kind: Purpose) -> &'static str {
    match kind {
        Purpose::Embedding => "the embedding model",
        Purpose::Ranking => "the ranking model",
    }
}

fn machine(findings: &Findings<'_>) -> String {
    let routes = findings.directions.routes();
    let described = |gpu: &Gpu| format!("the GPU {} with {}, driver {}", gpu.name, gigabytes(gpu.memory), gpu.driver);
    if !routes.offered.is_empty() {
        return format!("  This machine has {}.", routes.gpu.as_ref().map_or_default(described));
    }
    let hindrance = routes.hindrance();
    if findings.directions.usual() == Hardware::Gpu {
        format!("  The GPU is set, and it cannot be offered now: {hindrance}.")
    } else {
        format!("  No GPU of this machine runs the models: {hindrance}.")
    }
}

fn offers(findings: &Findings<'_>) -> Result<Vec<HostOffer>, Fault> {
    let mut offers = Vec::new();
    let mut slower = String::new();
    if findings.directions.usual() == Hardware::Gpu || !findings.directions.routes().offered.is_empty() {
        let on_gpu = findings.plan(&Siting::Here(Hardware::Gpu))?;
        let supplies = on_gpu.course.as_ref().and_then(|course| course.supplies.as_ref());
        let libraries = supplies.map(|supplies| supplies.libraries);
        let taken = libraries.map_or_default(|libraries| format!(", {} of its memory", gigabytes(libraries.memory)));
        slower = libraries.map_or_default(|libraries| format!("; about {} times slower", libraries.speed / CPU_SPEED));
        offers.push(HostOffer { host: ModelHost::Gpu, shown: format!("the GPU        {}{taken}", on_gpu.demand()) });
    }
    let demand = findings.plan(&Siting::Here(Hardware::Cpu))?.demand();
    offers.push(HostOffer { host: ModelHost::Processor, shown: format!("the processor  {demand}{slower}") });
    if [Purpose::Embedding, Purpose::Ranking].into_iter().any(|kind| findings.wants(kind)) {
        let shown = "a worker       on another machine, which holds the models; this one gets none".to_owned();
        offers.push(HostOffer { host: ModelHost::Worker, shown });
    }
    Ok(offers)
}

fn as_it_is(findings: &Findings<'_>) -> Option<String> {
    let set = Siting::as_set(&findings.config);
    let sited = |kind| {
        let place = set.remote(kind).map(|run| format!("on the worker at {}", run.worker.address));
        format!("{} {}", named(kind), place.unwrap_or_else(|| "on this machine".to_owned()))
    };
    let kinds = [Purpose::Embedding, Purpose::Ranking].into_iter().filter(|kind| findings.wants(*kind));
    let kinds: Vec<Purpose> = kinds.collect();
    let remote = kinds.iter().any(|kind| set.remote(*kind).is_some());
    remote.then(|| format!("  {KEEP}  as it is set: {}", kinds.into_iter().map(sited).collect::<Vec<_>>().join(", ")))
}

fn choices(numbers: usize, kept: Option<&str>) -> String {
    let mut words: Vec<String> = (1..=numbers).map(|number| number.to_string()).collect();
    words.extend(kept.map(str::to_owned));
    let last = words.pop().unwrap_or_default();
    if words.is_empty() { last } else { format!("{} or {last}", words.join(", ")) }
}

fn answered<T>(
    console: &mut Console<'_>,
    question: &str,
    usual: &str,
    accept: impl Fn(&str) -> Result<T, Fault>,
) -> Result<T, Fault> {
    loop {
        let written = console.ask(question, usual)?;
        match accept(&written) {
            Ok(accepted) => return Ok(accepted),
            Err(fault) => console.say(&format!("  {fault}"))?,
        }
    }
}

fn workers(console: &mut Console<'_>, findings: &Findings<'_>) -> Result<Siting, Fault> {
    console.say(WORKERS)?;
    let run = |worker: WorkerAt| RemoteRun { worker, certificate: None };
    let mut runs = ModelRuns::default();
    for kind in [Purpose::Embedding, Purpose::Ranking].into_iter().filter(|kind| findings.wants(*kind)) {
        let question = format!("  The worker of {}, as TOKEN@HOST:PORT", named(kind));
        runs = answered(console, &question, "", |written| runs.clone().with(kind, run(worker_at(written)?)))?;
    }
    let certificate = answered(console, ASKED_CERTIFICATE, THE_STORE, |written| {
        let file = (written != THE_STORE).then(|| PathBuf::from(written));
        vouched(findings.packages.home, file)
    })?;
    Ok(Siting::Away(runs.vouched_by(certificate.as_ref())))
}

fn chosen(
    console: &mut Console<'_>,
    offers: &[HostOffer],
    kept: Option<&str>,
    proposed: &str,
) -> Result<Option<ModelHost>, Fault> {
    answered(console, "  Your choice", proposed, |written| {
        let word = written.to_ascii_lowercase();
        if kept == Some(word.as_str()) {
            return Ok(None);
        }
        let meant = |offer: &HostOffer, number: usize| {
            number.to_string() == word || offer.host.words().contains(&word.as_str())
        };
        let found = offers.iter().zip(1_usize..).find(|(offer, number)| meant(offer, *number));
        let unknown = || format!("`{written}` is no choice: type {}", choices(offers.len(), kept));
        found.map(|(offer, _)| Some(offer.host)).ok_or_else(|| Fault::Refused(unknown()))
    })
}

pub(crate) fn siting(console: &mut Console<'_>, findings: &Findings<'_>) -> Result<Siting, Fault> {
    console.title(1, WHAT_RUNS)?;
    console.say(&machine(findings))?;
    let usual = if findings.directions.usual() == Hardware::Gpu { ModelHost::Gpu } else { ModelHost::Processor };
    let mut proposed = String::new();
    let offers = offers(findings)?;
    for (offer, number) in offers.iter().zip(1_usize..) {
        console.say(&format!("  {number}  {}", offer.shown))?;
        if offer.host == usual {
            proposed = number.to_string();
        }
    }
    let as_it_is = as_it_is(findings);
    as_it_is.iter().try_for_each(|shown| console.say(shown))?;
    let kept = as_it_is.map(|_shown| KEEP);
    match chosen(console, &offers, kept, kept.unwrap_or(&proposed))? {
        None => Ok(Siting::as_set(&findings.config)),
        Some(ModelHost::Gpu) => Ok(Siting::Here(Hardware::Gpu)),
        Some(ModelHost::Processor) => Ok(Siting::Here(Hardware::Cpu)),
        Some(ModelHost::Worker) => workers(console, findings),
    }
}
