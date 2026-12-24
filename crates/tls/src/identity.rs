use std::path::Path;
use std::sync::{Arc, Mutex};

use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ParsedCertificate, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::version::TLS13;
use sift_core::held::locked;
use sift_core::text::BYTE_ORDER_MARK;

use crate::mistrust::{
    LOCKED_KEY, MISORDERED, Mistrust, NO_CERTIFICATE, NO_KEY, OTHER_KEY, UNREAD_CERTIFICATE, UNUSABLE_KEY,
};

const LOCKED_MARK: &[u8] = b"ENCRYPTED";

#[derive(Clone, Copy, Debug)]
pub struct Sourced<'a> {
    pub file: &'a Path,
    pub bytes: &'a [u8],
}

impl Sourced<'_> {
    fn text(&self) -> &[u8] {
        self.bytes.strip_prefix(BYTE_ORDER_MARK.to_string().as_bytes()).unwrap_or(self.bytes)
    }

    fn locked(&self) -> bool {
        self.bytes.windows(LOCKED_MARK.len()).any(|word| word == LOCKED_MARK)
    }

    pub(crate) fn unfit(&self, lack: &str) -> Mistrust {
        Mistrust::Unfit { file: self.file.to_owned(), lack: lack.to_owned() }
    }
}

#[derive(Debug)]
struct Renewable {
    held: Mutex<Arc<CertifiedKey>>,
}

impl ResolvesServerCert for Renewable {
    fn resolve(&self, _greeting: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(Arc::clone(&locked(&self.held)))
    }
}

#[derive(Clone, Debug)]
pub struct Presented {
    config: Arc<ServerConfig>,
    shown: Arc<Renewable>,
    provider: Arc<CryptoProvider>,
}

pub(crate) fn chain(certificate: &Sourced<'_>, lack: &str) -> Result<Vec<CertificateDer<'static>>, Mistrust> {
    let found: Result<Vec<CertificateDer<'static>>, _> = CertificateDer::pem_slice_iter(certificate.text()).collect();
    let chain = found.map_err(|_broken| certificate.unfit(UNREAD_CERTIFICATE))?;
    if chain.is_empty() { Err(certificate.unfit(lack)) } else { Ok(chain) }
}

fn certified(
    certificate: &Sourced<'_>,
    key: &Sourced<'_>,
    provider: &CryptoProvider,
) -> Result<CertifiedKey, Mistrust> {
    let chain = chain(certificate, NO_CERTIFICATE)?;
    let read = chain.iter().try_for_each(|one| ParsedCertificate::try_from(one).map(|_parsed| ()));
    read.map_err(|_unreadable| certificate.unfit(UNREAD_CERTIFICATE))?;
    let lack = if key.locked() { LOCKED_KEY } else { NO_KEY };
    let held = PrivateKeyDer::from_pem_slice(key.text()).map_err(|_absent| key.unfit(lack))?;
    let fits =
        |one: &CertificateDer<'static>| CertifiedKey::from_der(vec![one.clone()], held.clone_key(), provider).is_ok();
    CertifiedKey::from_der(chain.clone(), held.clone_key(), provider).map_err(|refused| {
        if !matches!(refused, rustls::Error::InconsistentKeys(_)) {
            key.unfit(UNUSABLE_KEY)
        } else if chain.iter().any(fits) {
            certificate.unfit(MISORDERED)
        } else {
            key.unfit(OTHER_KEY)
        }
    })
}

impl Presented {
    pub fn read(certificate: &Sourced<'_>, key: &Sourced<'_>) -> Result<Self, Mistrust> {
        let provider = Arc::new(default_provider());
        let first = Arc::new(certified(certificate, key, &provider)?);
        let shown = Arc::new(Renewable { held: Mutex::new(first) });
        let versioned = ServerConfig::builder_with_provider(Arc::clone(&provider)).with_protocol_versions(&[&TLS13]);
        let building = versioned.map_err(|error| Mistrust::Broken(error.to_string()))?;
        let resolver: Arc<dyn ResolvesServerCert> = Arc::<Renewable>::clone(&shown);
        let config = Arc::new(building.with_no_client_auth().with_cert_resolver(resolver));
        Ok(Self { config, shown, provider })
    }

    pub fn renew(&self, certificate: &Sourced<'_>, key: &Sourced<'_>) -> Result<(), Mistrust> {
        let fresh = Arc::new(certified(certificate, key, &self.provider)?);
        *locked(&self.shown.held) = fresh;
        Ok(())
    }

    #[must_use]
    pub fn config(&self) -> Arc<ServerConfig> {
        Arc::clone(&self.config)
    }
}
