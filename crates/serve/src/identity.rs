use sift_engine::certificate::PemPair;
use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_tls::identity::Presented;

pub struct Renewal {
    home: Home,
    files: PemPair,
    presented: Presented,
}

impl Renewal {
    pub(crate) fn begin(home: &Home, config: &Config) -> Result<Option<Self>, Fault> {
        let Some(files) = PemPair::named(config) else { return Ok(None) };
        let presented = files.presented(&files.read(home)?)?;
        Ok(Some(Self { home: home.clone(), files, presented }))
    }

    pub(crate) fn presented(&self) -> Presented {
        self.presented.clone()
    }

    pub fn renew(&self) -> Result<(), Fault> {
        self.files.renew(&self.presented, &self.files.read(&self.home)?)
    }
}
