use sift_core::time::Moment;
use sift_model::gpu::{gigabytes, gigabytes_had};
use sift_model::priced::PROCESSOR_GRAPHS;
use sift_model::unfit::Unfit;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelId};
use sift_plan::hung::{Failing, pause};
use sift_plan::ledger::{FormRoom, KEPT_FREE, RoomLacking};
use sift_plan::planner::{FormAt, failing, form_room};
use sift_plan::prices::Price;
use sift_plan::situation::Situation;

use crate::known::{CardsRead, DeviceQuote, DeviceRead, ModelKnown, SampleTaken, Unpriced, anew};
use crate::machine::{Machine, Stands};
use crate::pairing::{apart, prices};

pub(crate) const AND: &str = "; ";
const NO_CARD_KNOWN: &str = "no card is known";
const CARDS_SILENT: &str =
    "the cards are not read, and no model is loaded there until the graphics driver answers again";
const PROCESSOR_UNREAD: &str = "the processor's memory could not be read, so nothing is kept free there";
const CARDS_UNREAD: &str =
    "no device read so far can run it, and the graphics driver has not yet said which cards there are";
const CARDS_AWAITED: &str = "the graphics driver has not yet said which cards there are";
const TRIED_AGAIN: &str = "it is tried there again";
const TURN: &str = "it is loaded as soon as its turn comes";
const KEPT_OUT: &str = "it waits while a model of search keeps the memory for the searches that come";

#[derive(Clone, Copy)]
enum ModelPart {
    Itself,
    Lines,
}

impl ModelPart {
    const fn named(self) -> &'static str {
        match self {
            Self::Itself => "it",
            Self::Lines => "its lines model",
        }
    }
}

enum Hindrance<'a> {
    Unpriced { part: ModelPart, why: &'a Unpriced },
    Formless { part: ModelPart, withheld: Option<&'static str> },
    Apart,
    Struck,
    PutOff,
    Large { least: u64, most: u64 },
    Outgrown,
}

fn unlisted(known: &ModelKnown, device: DeviceId, part: ModelPart) -> Option<Hindrance<'_>> {
    let there = known.tried.get(&device)?;
    match &there.quote {
        DeviceQuote::Unpriced(why) => Some(Hindrance::Unpriced { part, why }),
        DeviceQuote::Listed(list) if !list.forms.is_empty() => None,
        DeviceQuote::Listed(_) if there.struck.is_some() => Some(Hindrance::Struck),
        DeviceQuote::Listed(list) => Some(Hindrance::Formless { part, withheld: list.withheld }),
    }
}

enum ModelThere<'a> {
    Open,
    Lacks(FormRoom),
    Unread,
    Hindered(Hindrance<'a>),
}

struct DeviceJudged<'a> {
    device: &'a DeviceRead,
    failure: Option<String>,
    there: ModelThere<'a>,
}

const fn lacking(found: FormRoom) -> Option<RoomLacking> {
    match found {
        FormRoom::Short(lacking) | FormRoom::Barred(lacking) => Some(lacking),
        FormRoom::Enough | FormRoom::Never => None,
    }
}

fn sized(machine: &Machine, at: Hosting, device: &DeviceRead, now: Moment) -> Option<ModelThere<'static>> {
    let most = device.total.saturating_sub(device.total / KEPT_FREE);
    let prices = prices(&machine.registry, at)?.sizes;
    let least = prices.iter().map(|price| price.bytes).min()?;
    if least > most {
        return Some(ModelThere::Hindered(Hindrance::Large { least, most }));
    }
    let form = |price: &Price| form_room(&machine.planner, FormAt { hosting: at, size: price.size }, now);
    let rooms: Vec<FormRoom> = prices.iter().filter(|price| price.bytes <= most).map(form).collect();
    if rooms.contains(&FormRoom::Enough) {
        return Some(ModelThere::Open);
    }
    let short = rooms.into_iter().filter_map(|found| Some((lacking(found)?.needs, found)));
    let soonest = short.min_by_key(|(needs, _)| *needs).map(|(_, found)| found);
    Some(soonest.map_or(ModelThere::Hindered(Hindrance::Outgrown), ModelThere::Lacks))
}

fn failure(machine: &Machine, known: &ModelKnown, at: Hosting) -> Option<String> {
    let there = known.tried.get(&at.device)?;
    let Some(reason) = &there.failed else { return there.struck.clone().or_else(|| there.crowded.clone()) };
    let next = match failing(&machine.planner, at) {
        Some(Failing { times, until: Some(_) }) => format!("{TRIED_AGAIN} after {} s", pause(times).as_secs()),
        Some(Failing { until: None, .. }) | None => TRIED_AGAIN.to_owned(),
    };
    Some(format!("{reason}: {next}"))
}

fn put_off(machine: &Machine, at: Hosting) -> Option<Hindrance<'static>> {
    let paused = failing(&machine.planner, at).is_some_and(|failing| failing.until.is_some());
    paused.then_some(Hindrance::PutOff)
}

fn judge_there<'a>(machine: &'a Machine, model: ModelId, device: &'a DeviceRead, now: Moment) -> DeviceJudged<'a> {
    let at = Hosting { model, device: device.id() };
    let known = machine.registry.model(model);
    let failure = known.and_then(|known| failure(machine, known, at));
    let lines = || machine.registry.model(known?.beside?);
    let own = known.and_then(|known| unlisted(known, at.device, ModelPart::Itself));
    let of_lines = own.or_else(|| unlisted(lines()?, at.device, ModelPart::Lines));
    let parted = || lines().filter(|_| apart(&machine.registry, at)).map(|_| Hindrance::Apart);
    let hindrance = of_lines.or_else(parted).or_else(|| put_off(machine, at));
    let there = hindrance.map_or_else(|| sized(machine, at, device, now), |one| Some(ModelThere::Hindered(one)));
    let silent = matches!((device.place, &machine.cards), (DevicePlace::Card(_), CardsRead::Unanswered { .. }));
    let there = match there {
        Some(hindered @ ModelThere::Hindered(_)) => hindered,
        Some(_) | None if silent => ModelThere::Unread,
        Some(there) => there,
        None => ModelThere::Open,
    };
    DeviceJudged { device, failure, there }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Open,
    CardsAwaited,
    NotNow,
    Unable,
}

pub(crate) struct ModelJudged<'a> {
    pub(crate) verdict: Verdict,
    hopeful: bool,
    cards_awaited: bool,
    kept_out: Option<&'static str>,
    driver: Option<String>,
    devices: Vec<DeviceJudged<'a>>,
}

fn graphless(why: &Unpriced) -> bool {
    matches!(why, Unpriced::Unfit(Unfit::Part { file, .. }) if file == PROCESSOR_GRAPHS)
}

fn faulty(one: &DeviceJudged<'_>) -> bool {
    matches!(one.there, ModelThere::Hindered(Hindrance::Unpriced { why, .. }) if !graphless(why))
}

pub(crate) fn judge(machine: &Machine, model: ModelId, now: Moment) -> ModelJudged<'_> {
    let devices: Vec<_> = machine.devices.values().map(|device| judge_there(machine, model, device, now)).collect();
    let hopeful = !devices.iter().any(faulty);
    let cards_awaited = machine.cards == CardsRead::Awaited;
    let verdict = if devices.is_empty() || devices.iter().any(|one| matches!(one.there, ModelThere::Open)) {
        Verdict::Open
    } else if cards_awaited && hopeful {
        Verdict::CardsAwaited
    } else if devices.iter().any(|one| matches!(one.there, ModelThere::Lacks(_))) {
        Verdict::NotNow
    } else {
        Verdict::Unable
    };
    ModelJudged { verdict, hopeful, cards_awaited, kept_out: None, driver: driver_told(machine), devices }
}

pub(crate) fn judge_waiting<'a>(
    machine: &'a Machine,
    situation: &Situation,
    model: ModelId,
    now: Moment,
) -> ModelJudged<'a> {
    ModelJudged { kept_out: situation.kept_out(model).then_some(KEPT_OUT), ..judge(machine, model, now) }
}

pub(crate) fn judge_unserved(machine: &Machine, model: ModelId, now: Moment) -> Option<ModelJudged<'_>> {
    let served = coming(machine, model) || stays(machine, model);
    (!served).then(|| judge(machine, model, now))
}

pub(crate) fn unable(machine: &Machine, model: ModelId, now: Moment) -> Option<String> {
    let judged = judge_unserved(machine, model, now)?;
    (judged.verdict == Verdict::Unable).then(|| why(&judged))
}

fn lacked(one: &DeviceJudged<'_>) -> Option<String> {
    let ModelThere::Lacks(found) = one.there else { return None };
    let RoomLacking { needs, free } = lacking(found)?;
    let (name, needs, free) = (&one.device.name, gigabytes(needs), gigabytes_had(free));
    Some(format!(
        "{name} has too little memory free for it: it is loaded once {needs} are free there, with the tenth that \
         stays free, and {free} are now, counting what sift's own models hold"
    ))
}

fn hindered(one: &DeviceJudged<'_>) -> Option<String> {
    let ModelThere::Hindered(hindrance) = &one.there else { return None };
    let name = &one.device.name;
    match hindrance {
        Hindrance::Unpriced { part: ModelPart::Itself, why } => Some(why.to_string()),
        Hindrance::Unpriced { part: ModelPart::Lines, why } => {
            Some(format!("{name} cannot run its lines model: {why}"))
        }
        Hindrance::Formless { part, withheld: None } => {
            Some(format!("there is no form of {} for {name}", part.named()))
        }
        Hindrance::Formless { part, withheld: Some(file) } => Some(format!(
            "{name} cannot run {}: {file} does not lie among the libraries, and `sift setup` brings them",
            part.named()
        )),
        Hindrance::Apart => Some(format!("{name} has no forms of it and of its lines model that run together")),
        Hindrance::Struck | Hindrance::PutOff => None,
        Hindrance::Large { least, most } => Some(format!(
            "{name} is too small for it: it takes at least {}, and beyond the tenth kept free {name} has {}",
            gigabytes(*least),
            gigabytes_had(*most)
        )),
        Hindrance::Outgrown => Some(format!(
            "{name} is too small for it: loaded there alone twice, it left less than the tenth kept free; {}",
            anew("it tried")
        )),
    }
}

fn failed(one: &DeviceJudged<'_>) -> Option<String> {
    Some(format!("{} could not load it: {}", one.device.name, one.failure.as_ref()?))
}

fn marked(one: &DeviceJudged<'_>) -> Option<String> {
    match one.there {
        ModelThere::Lacks(FormRoom::Barred(_)) => lacked(one),
        ModelThere::Hindered(Hindrance::Outgrown) => hindered(one),
        ModelThere::Open | ModelThere::Lacks(_) | ModelThere::Unread | ModelThere::Hindered(_) => None,
    }
}

fn wrong_with_files(judged: &ModelJudged<'_>) -> Option<String> {
    let mut whys = judged.devices.iter().filter_map(|one| match &one.there {
        ModelThere::Hindered(Hindrance::Formless { .. }) => None,
        ModelThere::Hindered(Hindrance::Unpriced { why, .. }) => Some(Some(why.to_string())),
        ModelThere::Open | ModelThere::Lacks(_) | ModelThere::Unread | ModelThere::Hindered(_) => Some(None),
    });
    let first = whys.next()??;
    let same = whys.all(|why| why.as_ref() == Some(&first));
    (same && judged.devices.iter().all(|one| one.failure.is_none())).then_some(first)
}

pub(crate) fn remarks(judged: &ModelJudged<'_>) -> Vec<String> {
    let devices = || judged.devices.iter();
    devices().filter_map(failed).chain(devices().filter_map(marked)).collect()
}

fn reasons(judged: &ModelJudged<'_>) -> Vec<String> {
    let devices = || judged.devices.iter();
    let mut said: Vec<String> = devices().filter_map(failed).collect();
    for sentence in devices().filter_map(hindered) {
        if !said.contains(&sentence) {
            said.push(sentence);
        }
    }
    said.extend(devices().filter_map(lacked));
    said
}

pub(crate) fn cards_hindered(judged: &ModelJudged<'_>) -> Vec<String> {
    let cards = judged.devices.iter().filter(|one| matches!(one.device.place, DevicePlace::Card(_)));
    cards.filter_map(|one| hindered(one).or_else(|| lacked(one))).collect()
}

fn awaiting(judged: &ModelJudged<'_>) -> Vec<String> {
    let mut said = remarks(judged);
    said.extend(judged.cards_awaited.then(|| CARDS_AWAITED.to_owned()));
    said.extend(judged.driver.clone());
    said.extend(judged.kept_out.map(str::to_owned));
    if said.is_empty() { vec![TURN.to_owned()] } else { said }
}

pub(crate) fn why(judged: &ModelJudged<'_>) -> String {
    let said = match judged.verdict {
        Verdict::Open => awaiting(judged),
        Verdict::CardsAwaited => {
            let devices = || judged.devices.iter();
            let there = devices().filter_map(|one| marked(one).or_else(|| lacked(one)));
            devices().filter_map(failed).chain(there).chain(std::iter::once(CARDS_UNREAD.to_owned())).collect()
        }
        Verdict::NotNow | Verdict::Unable => {
            let said = wrong_with_files(judged).map_or_else(|| reasons(judged), |why| vec![why]);
            let driver = judged.driver.iter().filter(|_| judged.hopeful).cloned();
            said.into_iter().chain(driver).collect()
        }
    };
    said.join(AND)
}

pub(crate) fn coming(machine: &Machine, model: ModelId) -> bool {
    let Some(known) = machine.registry.model(model) else { return false };
    let beside = known.beside.and_then(|beside| machine.registry.model(beside));
    [Some(known), beside].into_iter().flatten().any(|one| machine.coming.awaited(&one.package))
}

fn stays(machine: &Machine, model: ModelId) -> bool {
    let mut hosted = machine.workers.values().filter_map(|seat| seat.hosted.get(&model));
    hosted.any(|hosted| hosted.stands != Stands::Leaving)
}

pub(crate) fn driver_told(machine: &Machine) -> Option<String> {
    let CardsRead::Unanswered { why } = &machine.cards else { return None };
    let known = machine.devices.keys().any(|device| matches!(device.place, DevicePlace::Card(_)));
    Some(format!("{}: {why}", if known { CARDS_SILENT } else { NO_CARD_KNOWN }))
}

pub(crate) fn processor_told(machine: &Machine) -> Option<String> {
    (machine.processor == SampleTaken::Unread).then(|| PROCESSOR_UNREAD.to_owned())
}
