use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::version::TLS13;
use rustls::{AlertDescription, CertificateError, ClientConfig, RootCertStore};

use crate::identity::{Sourced, chain};
use crate::mistrust::{Blemish, Lapse, Mistrust, NO_AUTHORITY, UNREAD_CERTIFICATE};

const NO_ROOT: &str = "the store is empty";
const HUNG_UP: [ErrorKind; 4] =
    [ErrorKind::UnexpectedEof, ErrorKind::ConnectionReset, ErrorKind::ConnectionAborted, ErrorKind::BrokenPipe];
const MOST_CAUSE: usize = 200;
const AUTHORITY_SHOWN: &str = "CaUsedAsEndEntity";

#[derive(Clone, Debug)]
pub struct Trusted {
    config: Arc<ClientConfig>,
}

impl Trusted {
    pub fn read(authority: &[u8], file: &Path) -> Result<Self, Mistrust> {
        let source = Sourced { file, bytes: authority };
        let mut roots = RootCertStore::empty();
        for certificate in chain(&source, NO_AUTHORITY)? {
            roots.add(certificate).map_err(|_unfit| source.unfit(UNREAD_CERTIFICATE))?;
        }
        Self::rooted(roots)
    }

    pub fn platform() -> Result<Self, Mistrust> {
        let held = rustls_native_certs::load_native_certs();
        Self::among(held.certs, held.errors.first().map(ToString::to_string))
    }

    pub fn among(certificates: Vec<CertificateDer<'static>>, lack: Option<String>) -> Result<Self, Mistrust> {
        let mut roots = RootCertStore::empty();
        let _counted = roots.add_parsable_certificates(certificates);
        let why = lack.unwrap_or_else(|| NO_ROOT.to_owned());
        if roots.is_empty() { Err(Mistrust::Rootless(why)) } else { Self::rooted(roots) }
    }

    fn rooted(roots: RootCertStore) -> Result<Self, Mistrust> {
        let versioned =
            ClientConfig::builder_with_provider(Arc::new(default_provider())).with_protocol_versions(&[&TLS13]);
        let building = versioned.map_err(|error| Mistrust::Broken(error.to_string()))?;
        Ok(Self { config: Arc::new(building.with_root_certificates(roots).with_no_client_auth()) })
    }

    #[must_use]
    pub fn config(&self) -> Arc<ClientConfig> {
        Arc::clone(&self.config)
    }
}

pub fn server_name(address: &str) -> Result<ServerName<'static>, Mistrust> {
    let host = address.rsplit_once(':').map_or(address, |(host, _port)| host);
    let host = host.strip_prefix('[').and_then(|inner| inner.strip_suffix(']')).unwrap_or(host);
    ServerName::try_from(host.to_owned()).map_err(|_unnamed| Mistrust::Unnamed(address.to_owned()))
}

fn unvouched(why: &CertificateError) -> Mistrust {
    if matches!(why, CertificateError::Expired | CertificateError::ExpiredContext { .. }) {
        return Mistrust::Blemished(Blemish::Expired);
    }
    if matches!(why, CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. }) {
        return Mistrust::Blemished(Blemish::Early);
    }
    if matches!(why, CertificateError::InvalidPurpose | CertificateError::InvalidPurposeContext { .. }) {
        return Mistrust::Blemished(Blemish::Aimless);
    }
    if matches!(why, CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }) {
        return Mistrust::Blemished(Blemish::Misnamed);
    }
    let cause = format!("{why:?}");
    if cause.contains(AUTHORITY_SHOWN) {
        return Mistrust::Blemished(Blemish::Authority);
    }
    Mistrust::Unvouched(cause.chars().take(MOST_CAUSE).collect())
}

#[must_use]
pub fn mistrusted(error: &rustls::Error) -> Mistrust {
    if let rustls::Error::InvalidCertificate(why) = error {
        return unvouched(why);
    }
    if matches!(error, rustls::Error::InvalidMessage(_)) {
        return Mistrust::Lapsed(Lapse::Plain);
    }
    let outdated = matches!(
        error,
        rustls::Error::AlertReceived(AlertDescription::ProtocolVersion) | rustls::Error::PeerIncompatible(_)
    );
    if outdated { Mistrust::Lapsed(Lapse::Outdated) } else { Mistrust::Broken(error.to_string()) }
}

#[must_use]
pub fn broken(error: &io::Error) -> Mistrust {
    if let Some(refused) = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()) {
        return mistrusted(refused);
    }
    if HUNG_UP.contains(&error.kind()) {
        Mistrust::Lapsed(Lapse::Closed)
    } else if error.kind() == ErrorKind::TimedOut {
        Mistrust::Lapsed(Lapse::Late)
    } else {
        Mistrust::Broken(error.to_string())
    }
}
