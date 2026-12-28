use std::io;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_plan::hung::WORKER_SILENT;
use sift_reach::dial::Dialer;
use sift_tls::duplex::TlsLink;
use sift_tls::link::{Hurry, PlainLink};
use sift_tls::mistrust::{Lapse, Mistrust};
use sift_tls::trust::Trusted;

use crate::fault::WorkerFault;
use crate::link::Wires;

const UNANSWERED: [io::ErrorKind; 4] = [
    io::ErrorKind::ConnectionRefused,
    io::ErrorKind::TimedOut,
    io::ErrorKind::HostUnreachable,
    io::ErrorKind::NetworkUnreachable,
];
const AGENT_REACH: Duration = Duration::from_secs(5);
const AGENT_GREETING: Duration = Duration::from_secs(5);

pub struct AgentAt {
    pub address: String,
    pub trusted: Option<Trusted>,
}

fn unreached(address: &str, error: impl std::fmt::Display) -> String {
    format!("the agent {address} that runs the models could not be reached: {error}")
}

fn unconnected(address: &str, error: &io::Error) -> WorkerFault {
    if UNANSWERED.contains(&error.kind()) {
        WorkerFault::Unreachable(unreached(address, error))
    } else {
        WorkerFault::Ended(unreached(address, error))
    }
}

pub fn dialled(dialer: &Dialer, at: &AgentAt, clock: &Arc<dyn Clock>) -> Result<Wires, WorkerFault> {
    let address = at.address.as_str();
    let refused = |error: io::Error| unconnected(address, &error);
    let stream = dialer.connected(address, AGENT_REACH).map_err(refused)?;
    stream.set_nodelay(true).map_err(refused)?;
    let Some(trusted) = &at.trusted else {
        return Wires::over(PlainLink::over(stream), WORKER_SILENT).map_err(refused);
    };
    let hurry = Hurry { clock: Arc::clone(clock), deadline: Deadline::within(clock.as_ref(), AGENT_GREETING) };
    let link = TlsLink::joined(stream, trusted, address, hurry).map_err(|mistrust| {
        let advice = mistrust.advice();
        let said = format!("the agent {address} was not greeted over TLS: {mistrust}{advice}");
        let passing = matches!(mistrust, Mistrust::Broken(_) | Mistrust::Lapsed(Lapse::Closed | Lapse::Late));
        if passing { WorkerFault::Unreachable(said) } else { WorkerFault::Refused(said) }
    })?;
    Wires::over(link, WORKER_SILENT).map_err(refused)
}
