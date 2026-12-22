use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_tls::identity::{Presented, Sourced};
use sift_tls::mistrust::Mistrust;

const MOST_PEM: u64 = 1 << 20;
const PEM_PATIENCE: Duration = Duration::from_secs(5);
const CERTIFICATE: &str = "`door.certificate`";
const KEY: &str = "`door.key`";

pub(crate) struct PemFile<'a> {
    pub(crate) role: &'a str,
    pub(crate) file: &'a Path,
}

pub(crate) fn unfit(role: &str, mistrust: &Mistrust) -> Fault {
    Fault::Refused(format!("{role}: {mistrust}"))
}

pub(crate) fn pem(home: &Home, named: &PemFile<'_>) -> Result<Vec<u8>, Fault> {
    let unread =
        |cause: &dyn Display| Fault::Refused(format!("{}: {cause}: give a PEM file that sift may read", named.role));
    let length = home.files.length(named.file).map_err(|failure| unread(&failure))?;
    if length > MOST_PEM {
        return Err(unread(&format!("{} holds more than {} MiB", named.file.display(), MOST_PEM >> 20)));
    }
    let deadline = Deadline::within(home.clock.as_ref(), PEM_PATIENCE);
    home.files.read(named.file, 0, length, deadline).map_err(|failure| unread(&failure))
}

struct PemPair {
    certificate: PathBuf,
    key: PathBuf,
}

struct PemBytes {
    certificate: Vec<u8>,
    key: Vec<u8>,
}

impl PemPair {
    fn read(&self, home: &Home) -> Result<PemBytes, Fault> {
        let certificate = pem(home, &PemFile { role: CERTIFICATE, file: &self.certificate })?;
        let key = pem(home, &PemFile { role: KEY, file: &self.key })?;
        Ok(PemBytes { certificate, key })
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
}

pub struct Renewal {
    home: Home,
    files: PemPair,
    presented: Presented,
}

impl Renewal {
    pub(crate) fn begin(home: &Home, config: &Config) -> Result<Option<Self>, Fault> {
        let (Some(certificate), Some(key)) = (&config.certificate, &config.key) else { return Ok(None) };
        let files = PemPair { certificate: certificate.clone(), key: key.clone() };
        let drawn = files.read(home)?;
        let presented = Presented::read(&files.certificate(&drawn), &files.key(&drawn));
        let presented = presented.map_err(|mistrust| files.unshown(&mistrust))?;
        Ok(Some(Self { home: home.clone(), files, presented }))
    }

    pub(crate) fn presented(&self) -> Presented {
        self.presented.clone()
    }

    pub fn renew(&self) -> Result<(), Fault> {
        let drawn = self.files.read(&self.home)?;
        let renewed = self.presented.renew(&self.files.certificate(&drawn), &self.files.key(&drawn));
        renewed.map_err(|mistrust| self.files.unshown(&mistrust))
    }
}
