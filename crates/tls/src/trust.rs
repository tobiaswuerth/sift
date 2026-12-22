use std::io;
use std::path::Path;
use std::sync::Arc;

use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::version::TLS13;
use rustls::{AlertDescription, CertificateError, ClientConfig, RootCertStore};

use crate::mistrust::{Blemish, Mistrust, NO_AUTHORITY};

const NO_ROOT: &str = "the store is empty";
const AUTHORITY_SHOWN: &str = "CaUsedAsEndEntity";

#[derive(Clone, Debug)]
pub struct Trusted {
    config: Arc<ClientConfig>,
}

fn unfit(file: &Path, lack: &str) -> Mistrust {
    Mistrust::Unfit { file: file.to_owned(), lack: lack.to_owned() }
}

impl Trusted {
    pub fn read(authority: &[u8], file: &Path) -> Result<Self, Mistrust> {
        let found: Result<Vec<CertificateDer<'static>>, _> = CertificateDer::pem_slice_iter(authority).collect();
        let chain = found.map_err(|_broken| unfit(file, NO_AUTHORITY))?;
        let mut roots = RootCertStore::empty();
        for certificate in chain {
            roots.add(certificate).map_err(|_unfit| unfit(file, NO_AUTHORITY))?;
        }
        if roots.is_empty() { Err(unfit(file, NO_AUTHORITY)) } else { Self::rooted(roots) }
    }

    pub fn platform() -> Result<Self, Mistrust> {
        let held = rustls_native_certs::load_native_certs();
        let mut roots = RootCertStore::empty();
        let _counted = roots.add_parsable_certificates(held.certs);
        let why = held.errors.first().map_or_else(|| NO_ROOT.to_owned(), ToString::to_string);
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

pub fn named(address: &str) -> Result<ServerName<'static>, Mistrust> {
    let host = address.rsplit_once(':').map_or(address, |(host, _port)| host);
    let host = host.strip_prefix('[').and_then(|inner| inner.strip_suffix(']')).unwrap_or(host);
    ServerName::try_from(host.to_owned()).map_err(|_unnamed| Mistrust::Unnamed(address.to_owned()))
}

fn unvouched(why: &CertificateError) -> Mistrust {
    if matches!(why, CertificateError::Expired | CertificateError::ExpiredContext { .. }) {
        return Mistrust::Blemished(Blemish::Expired);
    }
    if matches!(why, CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }) {
        return Mistrust::Blemished(Blemish::Misnamed);
    }
    let cause = format!("{why:?}");
    if cause.contains(AUTHORITY_SHOWN) { Mistrust::Blemished(Blemish::Authority) } else { Mistrust::Unvouched(cause) }
}

#[must_use]
pub fn mistrusted(error: &rustls::Error) -> Mistrust {
    if let rustls::Error::InvalidCertificate(why) = error {
        return unvouched(why);
    }
    if matches!(error, rustls::Error::InvalidMessage(_)) {
        return Mistrust::Plain;
    }
    let outdated = matches!(
        error,
        rustls::Error::AlertReceived(AlertDescription::ProtocolVersion) | rustls::Error::PeerIncompatible(_)
    );
    if outdated { Mistrust::Outdated } else { Mistrust::Broken(error.to_string()) }
}

#[must_use]
pub fn broken(error: &io::Error) -> Mistrust {
    let inner = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>());
    match inner {
        Some(refused) => mistrusted(refused),
        None if error.kind() == io::ErrorKind::UnexpectedEof => Mistrust::Closed,
        None => Mistrust::Broken(error.to_string()),
    }
}
