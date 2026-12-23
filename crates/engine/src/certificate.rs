use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_tls::expiry::{Validity, expiry};
use sift_tls::identity::{Presented, Sourced};
use sift_tls::mistrust::Mistrust;

use crate::config::Config;
use crate::fault::Fault;
use crate::home::Home;
use crate::reply::{CertificateState, CertificateStatus};

const MOST_PEM: u64 = 1 << 20;
const PEM_PATIENCE: Duration = Duration::from_secs(5);
const CERTIFICATE: &str = "`door.certificate`";
const KEY: &str = "`door.key`";
pub const WARNED_DAYS: u64 = 7;
const WARNED_AHEAD: Duration = Duration::from_hours(WARNED_DAYS * 24);

pub struct PemFile<'a> {
    pub role: &'a str,
    pub file: &'a Path,
}

#[must_use]
pub fn unfit(role: &str, mistrust: &Mistrust) -> Fault {
    Fault::Refused(format!("{role}: {mistrust}"))
}

pub fn pem(home: &Home, named: &PemFile<'_>) -> Result<Vec<u8>, Fault> {
    let unread =
        |cause: &dyn Display| Fault::Refused(format!("{}: {cause}: give a PEM file that sift may read", named.role));
    let length = home.files.length(named.file).map_err(|failure| unread(&failure))?;
    if length > MOST_PEM {
        return Err(unread(&format!("{} holds more than {} MiB", named.file.display(), MOST_PEM >> 20)));
    }
    let deadline = Deadline::within(home.clock.as_ref(), PEM_PATIENCE);
    home.files.read(named.file, 0, length, deadline).map_err(|failure| unread(&failure))
}

pub struct PemPair {
    certificate: PathBuf,
    key: PathBuf,
}

pub struct PemBytes {
    certificate: Vec<u8>,
    key: Vec<u8>,
}

impl PemPair {
    #[must_use]
    pub fn named(config: &Config) -> Option<Self> {
        let (Some(certificate), Some(key)) = (&config.certificate, &config.key) else { return None };
        Some(Self { certificate: certificate.clone(), key: key.clone() })
    }

    pub fn read(&self, home: &Home) -> Result<PemBytes, Fault> {
        let certificate = pem(home, &PemFile { role: CERTIFICATE, file: &self.certificate })?;
        let key = pem(home, &PemFile { role: KEY, file: &self.key })?;
        Ok(PemBytes { certificate, key })
    }

    pub fn presented(&self, drawn: &PemBytes) -> Result<Presented, Fault> {
        Presented::read(&self.certificate(drawn), &self.key(drawn)).map_err(|mistrust| self.unshown(&mistrust))
    }

    pub fn renew(&self, presented: &Presented, drawn: &PemBytes) -> Result<(), Fault> {
        presented.renew(&self.certificate(drawn), &self.key(drawn)).map_err(|mistrust| self.unshown(&mistrust))
    }

    fn certificate<'a>(&'a self, drawn: &'a PemBytes) -> Sourced<'a> {
        Sourced { file: &self.certificate, bytes: &drawn.certificate }
    }

    fn key<'a>(&'a self, drawn: &'a PemBytes) -> Sourced<'a> {
        Sourced { file: &self.key, bytes: &drawn.key }
    }

    fn unshown(&self, mistrust: &Mistrust) -> Fault {
        let of_key = matches!(mistrust, Mistrust::Unfit { file, .. } if *file == self.key);
        unfit(if of_key { KEY } else { CERTIFICATE }, mistrust)
    }

    fn examined(&self, home: &Home, now: Duration) -> Result<CertificateStatus, Fault> {
        let drawn = self.read(home)?;
        let validity = expiry(&self.certificate(&drawn)).map_err(|mistrust| self.unshown(&mistrust))?;
        let state = self
            .presented(&drawn)
            .map_or_else(|fault| CertificateState::Unfit(fault.to_string()), |_shown| timely(&validity, now));
        let Validity { begins, ends } = validity;
        Ok(CertificateStatus { file: self.told(), begins: Some(begins.written), ends: Some(ends.written), state })
    }

    fn told(&self) -> String {
        self.certificate.to_string_lossy().into_owned()
    }
}

fn timely(validity: &Validity, now: Duration) -> CertificateState {
    let ends = validity.ends.since_1970;
    if ends <= now {
        CertificateState::Ended
    } else if validity.begins.since_1970 > now {
        CertificateState::Early
    } else if ends.saturating_sub(now) <= WARNED_AHEAD {
        CertificateState::Ending
    } else {
        CertificateState::Sound
    }
}

pub(crate) fn door_certificate(home: &Home, config: &Config, now: Duration) -> Option<CertificateStatus> {
    let files = PemPair::named(config).filter(|_| config.listen.is_some())?;
    Some(files.examined(home, now).unwrap_or_else(|fault| CertificateStatus {
        file: files.told(),
        begins: None,
        ends: None,
        state: CertificateState::Unfit(fault.to_string()),
    }))
}
