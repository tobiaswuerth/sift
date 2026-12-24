use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_tls::expiry::{Validity, expiry};
use sift_tls::identity::{Presented, Sourced};
use sift_tls::mistrust::Mistrust;
use sift_tls::pem::pem;
use sift_tls::trust::Trusted;

use crate::config::Config;
use crate::fault::Fault;
use crate::home::Home;
use crate::reply::{CertificateState, CertificateStatus};

const CERTIFICATE: &str = "`door.certificate`";
const KEY: &str = "`door.key`";
pub const WARNED_DAYS: u64 = 7;
const WARNED_AHEAD: Duration = Duration::from_hours(WARNED_DAYS * 24);

pub struct PemFile<'a> {
    pub role: &'a str,
    pub file: &'a Path,
}

fn unfit(role: &str, mistrust: &Mistrust) -> Fault {
    Fault::Refused(format!("{role}: {mistrust}"))
}

fn read(home: &Home, named: &PemFile<'_>) -> Result<Vec<u8>, Fault> {
    pem(home.files.as_ref(), home.clock.as_ref(), named.file).map_err(|mistrust| unfit(named.role, &mistrust))
}

pub fn vouching(home: &Home, named: &PemFile<'_>) -> Result<Trusted, Fault> {
    let bytes = read(home, named)?;
    Trusted::read(&bytes, named.file).map_err(|mistrust| unfit(named.role, &mistrust))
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
        let certificate = read(home, &PemFile { role: CERTIFICATE, file: &self.certificate })?;
        let key = read(home, &PemFile { role: KEY, file: &self.key })?;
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
