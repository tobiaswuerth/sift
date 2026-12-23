use std::net::IpAddr;
use std::time::Duration;

use sift_core::num::wide;
use sift_core::time::spanned;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{Header, Outgoing, Patience, Responded, responded};
use sift_reach::unanswered::Unanswered;
use sift_tls::mistrust::{Blemish, Mistrust};

use crate::http::exchange::{Assurance, CALL_PATH, DOOR_SIGN, JSON, MOST_BODY, Post, Posted};
use crate::wire::replies::settled;
use crate::wire::requests::encoded;

const MOST_ANSWER: usize = 64 << 20;
const CONNECT_REACH: Duration = Duration::from_secs(2);
const LEAST_WAIT: Duration = Duration::from_millis(1);
const NAME_IT: &str = ": name the certificate that vouches for it when adding its collection (`--certificate FILE`), its \
                       authority's or, where it signed itself, its own";
const OWN_CERTIFICATE: &str = ": its operator gives the door a certificate of its own, issued by that authority or \
                               signed by itself without CA:TRUE";
const NEW_CERTIFICATE: &str = ": its operator gives it a new one";
const BY_ITS_NAME: &str = ": call it by a name its certificate holds, or have it given a certificate for this name";
const GIVE_IT_ONE: &str = ": where it is a sift door, its operator gives it a certificate and a key with `sift door`";
const UP_TO_DATE: &str = ": its operator brings it up to date";
const AGAIN: &str = ": try again";

const fn advised(mistrust: &Mistrust) -> &'static str {
    match mistrust {
        Mistrust::Unvouched(_) | Mistrust::Rootless(_) => NAME_IT,
        Mistrust::Blemished(Blemish::Authority) => OWN_CERTIFICATE,
        Mistrust::Blemished(Blemish::Expired) => NEW_CERTIFICATE,
        Mistrust::Blemished(Blemish::Misnamed) => BY_ITS_NAME,
        Mistrust::Plain => GIVE_IT_ONE,
        Mistrust::Outdated => UP_TO_DATE,
        Mistrust::Closed => AGAIN,
        Mistrust::Unnamed(_) | Mistrust::Unfit { .. } | Mistrust::Broken(_) => "",
    }
}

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
                let advice = advised(&mistrust);
                Posted::Unreachable(format!("{address} was not greeted over TLS: {mistrust}{advice}"))
            }
            Unanswered::Hushed(said) => {
                let within = spanned(self.greeting);
                Posted::Unreachable(format!("{address} did not finish the TLS greeting within {within} ({said})"))
            }
            Unanswered::Gone(said) => Posted::Gone(format!("{address} broke off the call: {said}")),
            Unanswered::Foreign(said) => Posted::Foreign(format!("{address} broke off the call: {said}")),
            Unanswered::Unwritten(said) => failed(format!("the call to {address} cannot be written: {said}")),
            Unanswered::Overlong(said) => failed(format!("{address} answered past what is read: {said}")),
            Unanswered::Late(said) => {
                failed(format!("{address} did not answer within {} ({said})", spanned(self.most)))
            }
        }
    }
}

fn signed(answered: &Responded) -> bool {
    answered.header("server").is_some_and(|sign| sign == DOOR_SIGN)
}

pub(crate) fn post(dialer: &Dialer, request: &Post<'_>, wait: Duration) -> Result<Reply, Posted> {
    let (address, call) = (request.address, request.call);
    let body = encoded(call);
    if body.len() > MOST_BODY {
        let held = body.len();
        let most = MOST_BODY >> 20;
        let reason =
            format!("the call holds {held} bytes, and a door takes at most {most} MiB: ask for less in one call");
        return Err(Posted::Settled(Fault::Misasked(reason)));
    }
    let waited = Waited { address, greeting: request.greeting, most: wait.max(LEAST_WAIT) };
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
    let answered = responded(dialer, &asked, patience, &vouching).map_err(|error| waited.posted(error))?;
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
