use std::fmt;
use std::ops::Range;
use std::time::Duration;

use sift_model::offered::SCHEME;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{Header, Outgoing, Patience, Responded, responded};
use sift_reach::unanswered::Unanswered;
use sift_tls::trust::Trusted;

use crate::transport::{Arrival, Download, Hurdle, Served, Slice, Transport, Unreached};
use crate::unfetched::Unfetched;

pub const CLIENT: &str = concat!("sift/", env!("CARGO_PKG_VERSION"));
const HTTPS_PORT: &str = "443";
const HTTPS_REACH: Duration = Duration::from_secs(10);
const PLAIN_BYTES: &str = "identity";
const LONGEST_CODING: usize = 32;
const STATUS_WHOLE: u16 = 200;
const STATUS_PART: u16 = 206;
const STATUS_MOVED: Range<u16> = 300..400;
const NO_HTTPS: &str = "it is no HTTPS address";
const NO_ANSWER: &str = "it did not answer in time";
const NO_CONNECTION: &str = "no connection was made";

pub struct Https {
    trusted: Trusted,
    client: String,
    dialer: Dialer,
}

struct Hosted<'a> {
    host: &'a str,
    reach: String,
    path: &'a str,
}

impl Hosted<'_> {
    fn stopped(&self, hurdle: Hurdle, cause: &dyn fmt::Display) -> Unreached {
        Unreached { hurdle, host: self.host.to_owned(), cause: cause.to_string() }
    }

    fn unanswered(&self, unanswered: &Unanswered) -> Unreached {
        match unanswered {
            Unanswered::Ungreeted(mistrust) => self.stopped(Hurdle::Greeting, mistrust),
            Unanswered::Unreached(error) => self.stopped(Hurdle::Network, &format_args!("{NO_CONNECTION}: {error}")),
            Unanswered::Hushed => self.stopped(Hurdle::Greeting, &NO_ANSWER),
            Unanswered::Late | Unanswered::Silent | Unanswered::Withdrawn => self.stopped(Hurdle::Answer, &NO_ANSWER),
            Unanswered::Unwritten(said)
            | Unanswered::Gone(said)
            | Unanswered::Foreign(said)
            | Unanswered::Overlong(said) => self.stopped(Hurdle::Answer, said),
        }
    }
}

fn hosted(address: &str) -> Option<Hosted<'_>> {
    let rest = address.strip_prefix(SCHEME)?;
    let (host, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
    let ported = host.rsplit_once(':').is_some_and(|(_name, port)| port.bytes().all(|digit| digit.is_ascii_digit()));
    let reach = if ported { host.to_owned() } else { format!("{host}:{HTTPS_PORT}") };
    (!host.is_empty()).then_some(Hosted { host, reach, path })
}

struct Ranged {
    from: u64,
    last: Option<u64>,
    total: Option<u64>,
}

fn figure(written: &str) -> Option<u64> {
    let figures = written.trim();
    let digits = !figures.is_empty() && figures.bytes().all(|digit| digit.is_ascii_digit());
    digits.then(|| figures.parse().unwrap_or(u64::MAX))
}

fn ranged(written: &str) -> Option<Ranged> {
    let (first, rest) = written.strip_prefix("bytes ")?.split_once('-')?;
    let (last, total) = rest.split_once('/').unwrap_or((rest, ""));
    Some(Ranged { from: figure(first)?, last: figure(last), total: figure(total) })
}

fn sized(claims: &[Option<u64>], length: u64, fitting: Served) -> Served {
    let other = claims.iter().flatten().find(|said| **said != length);
    other.map_or(fitting, |said| Served::Missized { length, said: *said })
}

fn parted(range: &Ranged, stated: Option<u64>, asked: &Download<'_>) -> Served {
    let Slice { first, whole } = asked.slice.unwrap_or(Slice { first: 0, whole: asked.length });
    let within = |place: u64| place.checked_sub(first);
    let Some(from) = within(range.from) else { return Served::Refused(STATUS_PART) };
    let ends = range.last.and_then(|last| within(last.saturating_add(1)));
    let adds = stated.map(|rest| from.saturating_add(rest));
    let fitting = sized(&[ends, adds], asked.length, Served::Part { from });
    sized(&[range.total], whole, fitting)
}

fn wanted_range(asked: &Download<'_>) -> Option<String> {
    let Some(Slice { first, .. }) = asked.slice else {
        return (asked.from > 0).then(|| format!("bytes={}-", asked.from));
    };
    let last = first.saturating_add(asked.length).saturating_sub(1);
    Some(format!("bytes={}-{last}", first.saturating_add(asked.from)))
}

fn answered(response: &Responded, asked: &Download<'_>) -> Served {
    let status = response.status();
    let refused = Served::Refused(status);
    if status != STATUS_WHOLE && status != STATUS_PART {
        return response.header("location").filter(|_| STATUS_MOVED.contains(&status)).map_or(refused, Served::Moved);
    }
    let coded = response.header("content-encoding").filter(|coding| !coding.trim().eq_ignore_ascii_case(PLAIN_BYTES));
    if let Some(coding) = coded {
        return Served::Encoded(coding.chars().filter(char::is_ascii_graphic).take(LONGEST_CODING).collect());
    }
    let stated = response.header("content-length").as_deref().and_then(figure);
    if status == STATUS_WHOLE {
        let length = asked.slice.map_or(asked.length, |slice| slice.whole);
        return sized(&[stated], length, Served::Whole);
    }
    let range = response.header("content-range").as_deref().and_then(ranged);
    range.map_or(refused, |range| parted(&range, stated, asked))
}

impl Https {
    #[must_use]
    pub fn new(trusted: Trusted, client: &str) -> Self {
        Self::through(Dialer::default(), trusted, client)
    }

    #[must_use]
    pub fn through(dialer: Dialer, trusted: Trusted, client: &str) -> Self {
        Self { trusted, client: client.to_owned(), dialer }
    }

    pub fn platform(client: &str) -> Result<Self, Unfetched> {
        let trusted = Trusted::platform().map_err(|mistrust| Unfetched::Rootless(mistrust.to_string()))?;
        Ok(Self::new(trusted, client))
    }

    fn arrived(&self, found: &Hosted<'_>, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let range = wanted_range(asked);
        let mut headers = vec![
            Header { name: "user-agent", value: &self.client },
            Header { name: "accept-encoding", value: PLAIN_BYTES },
        ];
        headers.extend(range.as_deref().map(|value| Header { name: "range", value }));
        let asking =
            Outgoing { address: &found.reach, host: found.host, path: found.path, headers: &headers, posted: None };
        let patience = Patience { reach: HTTPS_REACH, greeting: asked.patience, answer: asked.patience };
        let vouching = |_peer| Ok(Some(self.trusted.clone()));
        let response = responded(&self.dialer, &asking, patience, &vouching);
        let response = response.map_err(|unanswered| found.unanswered(&unanswered))?;
        Ok(Arrival { answered: answered(&response, asked), body: Box::new(response) })
    }
}

impl Transport for Https {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let Some(found) = hosted(asked.address) else {
            let host = asked.address.to_owned();
            return Err(Unreached { hurdle: Hurdle::Network, host, cause: NO_HTTPS.to_owned() });
        };
        self.arrived(&found, asked)
    }
}

pub fn secure() -> Result<Box<dyn Transport>, Unfetched> {
    Ok(Box::new(Https::platform(CLIENT)?))
}
