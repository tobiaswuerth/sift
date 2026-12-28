use std::net::IpAddr;
use std::time::Duration;

use sift_core::num::wide;
use sift_core::time::spanned;
use sift_engine::far::CallWait;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{
    Awaiting, Header, Outgoing, PULSE_EVERY, PULSE_SILENT, Patience, Pulse, Responded, Vouching, awaited, responded,
};
use sift_reach::unanswered::Unanswered;

use crate::http::exchange::{Assurance, CALL_PATH, DOOR_SIGN, JSON, MOST_BODY, Post, Posted};
use crate::wire::marks::PULSE_PATH;
use crate::wire::replies::settled;
use crate::wire::requests::encoded;

const MOST_ANSWER: usize = 64 << 20;
const CONNECT_REACH: Duration = Duration::from_secs(2);
const LEAST_WAIT: Duration = Duration::from_millis(1);
const PULSED: u16 = 200;

const fn failed(reason: String) -> Posted {
    Posted::Settled(Fault::Failed(reason))
}

struct Waited<'a> {
    address: &'a str,
    greeting: Duration,
    most: Duration,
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
            Unanswered::Silent => Posted::Settled(Fault::Unreachable(format!(
                "{address} gave no sign of life for ten seconds while the call ran: look whether the engine still runs, \
                 then ask again"
            ))),
        }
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
    let waited = Waited { address, greeting: request.greeting, most };
    let (path, bearer) = (format!("{CALL_PATH}{}", call.name()), format!("Bearer {}", request.token));
    let headers = [Header { name: "authorization", value: &bearer }, Header { name: "content-type", value: JSON }];
    let asked = Outgoing { address, host: address, path: &path, headers: &headers, posted: Some(&body) };
    let patience = Patience { reach: CONNECT_REACH.min(waited.most), greeting: waited.greeting, answer: waited.most };
    let vouching = |peer: IpAddr| match request.trust {
        Assurance::Signed => Ok(None),
        Assurance::Named(trusted) => Ok(Some(trusted.clone())),
        Assurance::Platform { near, .. } if near(&peer) => Ok(None),
        Assurance::Platform { roots, .. } => roots.trusted().map(Some),
    };
    let lives = || alive(dialer, request, &vouching);
    let pulse =
        (wait == CallWait::WhileAlive).then_some(Pulse { every: PULSE_EVERY, silent: PULSE_SILENT, alive: &lives });
    let answered =
        awaited(dialer, &asked, &Awaiting { patience, pulse }, &vouching).map_err(|error| waited.posted(error))?;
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
