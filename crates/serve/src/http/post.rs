use std::net::IpAddr;
use std::time::Duration;

use sift_core::num::wide;
use sift_core::time::spanned;
use sift_engine::far::CallWait;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_engine::secret::fresh;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{
    Awaiting, Header, Outgoing, PULSE_SILENT, Patience, Pulse, Responded, Vouching, awaited, responded,
};
use sift_reach::unanswered::Unanswered;
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::Trusted;

use crate::http::exchange::{
    Assurance, CALL_HEADER, CALL_PATH, DOOR_SIGN, JSON, MOST_BODY, Post, Posted, WITHDRAW_PATH,
};
use crate::wire::marks::PULSE_PATH;
use crate::wire::replies::settled;
use crate::wire::requests::{ANSWER_HEADER, answer_said, encoded};

const MOST_ANSWER: usize = 64 << 20;
const CONNECT_REACH: Duration = Duration::from_secs(2);
const LEAST_WAIT: Duration = Duration::from_millis(1);
const PULSED: u16 = 200;
const DOOR_UNTOLD: &str = "could not be told so: it ends the call by itself";

const fn failed(reason: String) -> Posted {
    Posted::Settled(Fault::Failed(reason))
}

struct Waited<'a> {
    address: &'a str,
    greeting: Duration,
    most: Duration,
    wait: CallWait,
}

impl Waited<'_> {
    fn posted(&self, unanswered: Unanswered) -> Posted {
        let address = self.address;
        match unanswered {
            Unanswered::Unreached(error) => Posted::Unreachable(format!("{address} could not be reached: {error}")),
            Unanswered::Ungreeted(mistrust) => {
                let advice = mistrust.advice();
                Posted::Unreachable(format!("{address} was not greeted over TLS: {mistrust}{advice}"))
            }
            Unanswered::Hushed => {
                let within = spanned(self.greeting);
                Posted::Unreachable(format!("{address} did not finish the TLS greeting within {within}: try again"))
            }
            Unanswered::Gone(said) => Posted::Gone(format!("{address} broke off the call: {said}")),
            Unanswered::Foreign(said) => Posted::Foreign(format!("{address} broke off the call: {said}")),
            Unanswered::Unwritten(said) => failed(format!("the call to {address} cannot be written: {said}")),
            Unanswered::Overlong(said) => failed(format!("{address} answered past what is read: {said}")),
            Unanswered::Late => failed(format!("{address} did not answer within {}", spanned(self.most))),
            Unanswered::Withdrawn => failed(format!("the call to {address} was taken back by whoever asked")),
            Unanswered::Silent => Posted::Settled(Fault::Unreachable(format!(
                "{address} gave no sign of life for ten seconds while the call ran: look whether the engine still runs, \
                 then ask again"
            ))),
        }
    }

    fn answered(&self, dialer: &Dialer, request: &Post<'_>, body: &[u8]) -> Result<Responded, Posted> {
        let address = self.address;
        let (path, bearer) = (format!("{CALL_PATH}{}", request.call.name()), format!("Bearer {}", request.token));
        let id = fresh().map_err(Posted::Settled)?;
        let answer = answer_said(request.call);
        let mut headers = vec![
            Header { name: "authorization", value: &bearer },
            Header { name: "content-type", value: JSON },
            Header { name: CALL_HEADER, value: &id },
        ];
        headers.extend(answer.as_deref().map(|value| Header { name: ANSWER_HEADER, value }));
        let asked = Outgoing { address, host: address, path: &path, headers: &headers, posted: Some(body) };
        let patience = Patience { reach: CONNECT_REACH.min(self.most), greeting: self.greeting, answer: self.most };
        let vouching = |peer: IpAddr| vouched(request.trust, peer);
        let lives = || alive(dialer, request, &vouching);
        let pulsed = self.wait == CallWait::WhileAlive;
        let pulse = pulsed.then_some(Pulse { every: request.pulse, silent: PULSE_SILENT, alive: &lives });
        let awaiting = Awaiting { patience, pulse, asker: Some(request.asker) };
        let answered = awaited(dialer, &asked, &awaiting, &vouching);
        if matches!(answered, Err(Unanswered::Withdrawn)) && !told_so(dialer, request, &vouching, &id) {
            let untold = format!("the call to {address} was taken back by whoever asked, and {address} {DOOR_UNTOLD}");
            return Err(failed(untold));
        }
        answered.map_err(|error| self.posted(error))
    }
}

fn vouched(trust: Assurance<'_>, peer: IpAddr) -> Result<Option<Trusted>, Mistrust> {
    match trust {
        Assurance::Signed => Ok(None),
        Assurance::Named(trusted) => Ok(Some(trusted.clone())),
        Assurance::Platform { near, .. } if near(&peer) => Ok(None),
        Assurance::Platform { roots, .. } => roots.trusted().map(Some),
    }
}

fn signed(answered: &Responded) -> bool {
    answered.header("server").is_some_and(|sign| sign == DOOR_SIGN)
}

fn alive(dialer: &Dialer, request: &Post<'_>, vouching: &Vouching<'_>) -> bool {
    let address = request.address;
    let asked = Outgoing { address, host: address, path: PULSE_PATH, headers: &[], posted: None };
    let answer = request.greeting.saturating_add(CONNECT_REACH);
    let patience = Patience { reach: CONNECT_REACH, greeting: request.greeting, answer };
    responded(dialer, &asked, patience, vouching).is_ok_and(|answered| answered.status() == PULSED || signed(&answered))
}

fn told_so(dialer: &Dialer, request: &Post<'_>, vouching: &Vouching<'_>, id: &str) -> bool {
    let (address, bearer) = (request.address, format!("Bearer {}", request.token));
    let headers = [Header { name: "authorization", value: &bearer }, Header { name: CALL_HEADER, value: id }];
    let asked = Outgoing { address, host: address, path: WITHDRAW_PATH, headers: &headers, posted: Some(&[]) };
    let answer = request.greeting.saturating_add(CONNECT_REACH);
    let patience = Patience { reach: CONNECT_REACH, greeting: request.greeting, answer };
    responded(dialer, &asked, patience, vouching).is_ok_and(|answered| answered.status() == PULSED)
}

pub(crate) fn post(dialer: &Dialer, request: &Post<'_>, wait: CallWait) -> Result<Reply, Posted> {
    let (address, call) = (request.address, request.call);
    let body = encoded(call);
    if body.len() > MOST_BODY {
        let held = body.len();
        let most = MOST_BODY >> 20;
        let reason =
            format!("the call holds {held} bytes, and a door takes at most {most} MiB: ask for less in one call");
        return Err(Posted::Settled(Fault::Misasked(reason)));
    }
    let most = match wait {
        CallWait::Within(most) => most.max(LEAST_WAIT),
        CallWait::WhileAlive => CONNECT_REACH,
    };
    let waited = Waited { address, greeting: request.greeting, most, wait };
    let answered = waited.answered(dialer, request, &body)?;
    if matches!(request.trust, Assurance::Signed) && !signed(&answered) {
        return Err(Posted::Foreign(format!("{address} is answered by a program that is no sift door")));
    }
    if answered.promised() > wide(MOST_ANSWER) {
        return Err(failed(format!("{address} promised more than {} MiB: none of it is read", MOST_ANSWER >> 20)));
    }
    let status = answered.status();
    let reply = answered.whole(MOST_ANSWER).map_err(|error| waited.posted(error))?;
    settled(call, status, &reply).map_err(Posted::Settled)
}
