use std::path::PathBuf;
use std::time::Duration;

use sift_engine::config::Config;
use sift_engine::reply::{CertificateState, CertificateStatus};
use sift_testkit::papers::{Papers, Subject, issued};

use crate::rig::{NOW, Rig, Tested, status};

const DAY: Duration = Duration::from_hours(24);
const SECOND: Duration = Duration::from_secs(1);

fn papers(seed: u8, ends: Duration) -> Papers {
    issued(&Subject { seed, host: "sift.example", begins: 0, ends: ends.as_secs() })
}

struct Doorway {
    rig: Rig,
    certificate: PathBuf,
}

impl Doorway {
    fn showing(papers: &Papers) -> Result<Self, Box<dyn std::error::Error>> {
        let rig = Rig::new()?;
        rig.home.put("door.pem", papers.certificate.as_bytes())?;
        rig.home.put("door.key", papers.key.as_bytes())?;
        let certificate = rig.home.folder.join("door.pem");
        rig.home.write(&Config {
            listen: Some("127.0.0.1:0".to_owned()),
            certificate: Some(certificate.clone()),
            key: Some(rig.home.folder.join("door.key")),
            ..Config::default()
        })?;
        Ok(Self { rig, certificate })
    }

    fn told(&self) -> Result<Option<CertificateStatus>, Box<dyn std::error::Error>> {
        Ok(status(&self.rig.engine()?)?.certificate)
    }

    fn line(&self, ends: Option<&str>, state: CertificateState) -> CertificateStatus {
        let file = self.certificate.to_string_lossy().into_owned();
        let begins = ends.map(|_| "1970-01-01 00:00:00 UTC".to_owned());
        CertificateStatus { file, begins, ends: ends.map(str::to_owned), state }
    }
}

#[test]
fn status_warns_from_a_week_before_the_doors_certificate_ends() -> Tested {
    let cases = [
        (NOW + 8 * DAY, "2033-05-26 03:33:20 UTC", CertificateState::Sound),
        (NOW + 7 * DAY + SECOND, "2033-05-25 03:33:21 UTC", CertificateState::Sound),
        (NOW + 7 * DAY, "2033-05-25 03:33:20 UTC", CertificateState::Ending),
        (NOW + SECOND, "2033-05-18 03:33:21 UTC", CertificateState::Ending),
        (NOW, "2033-05-18 03:33:20 UTC", CertificateState::Ended),
        (NOW.saturating_sub(DAY), "2033-05-17 03:33:20 UTC", CertificateState::Ended),
    ];
    for (moment, written, state) in cases {
        let doorway = Doorway::showing(&papers(1, moment))?;
        assert_eq!(doorway.told()?, Some(doorway.line(Some(written), state)), "{written}");
    }
    Ok(())
}

#[test]
fn status_tells_a_certificate_that_is_not_valid_yet_and_from_when_it_is() -> Tested {
    const HOUR: Duration = Duration::from_hours(1);
    let dated = |seed, begins: Duration, ends: Duration| {
        issued(&Subject { seed, host: "sift.example", begins: begins.as_secs(), ends: ends.as_secs() })
    };
    let lasting = NOW + 80 * DAY;
    let cases = [
        (NOW + HOUR, lasting, "2033-05-18 04:33:20 UTC", CertificateState::Early),
        (NOW + SECOND, NOW + DAY, "2033-05-18 03:33:21 UTC", CertificateState::Early),
        (NOW, lasting, "2033-05-18 03:33:20 UTC", CertificateState::Sound),
        (NOW + HOUR, NOW, "2033-05-18 04:33:20 UTC", CertificateState::Ended),
    ];
    for (begins, ends, written, state) in cases {
        let told = Doorway::showing(&dated(1, begins, ends))?.told()?.ok_or("a line")?;
        assert_eq!((told.begins.as_deref(), told.state), (Some(written), state));
    }
    let (own, later) = (dated(1, NOW, lasting), dated(2, NOW + HOUR, lasting));
    let chained = Papers { certificate: format!("{}{}", own.certificate, later.certificate), key: own.key };
    let told = Doorway::showing(&chained)?.told()?.ok_or("a line")?;
    assert_eq!((told.begins.as_deref(), told.state), (Some("2033-05-18 04:33:20 UTC"), CertificateState::Early));
    Ok(())
}

#[test]
fn status_tells_a_key_that_does_not_belong_to_the_certificate_and_a_file_that_is_gone() -> Tested {
    let ends = NOW + 8 * DAY;
    let mixed = Papers { key: papers(2, ends).key, ..papers(1, ends) };
    let doorway = Doorway::showing(&mixed)?;
    let key = doorway.rig.home.folder.join("door.key");
    let said = format!(
        "`door.key`: {} holds a key that does not belong to the certificate: give the two that were made together",
        key.display()
    );
    let written = Some("2033-05-26 03:33:20 UTC");
    assert_eq!(doorway.told()?, Some(doorway.line(written, CertificateState::Unfit(said))));
    doorway.rig.home.put("door.pem", b"no certificate")?;
    let lacking = format!(
        "`door.certificate`: {} holds no certificate in PEM: give the certificate file, with its chain if it has one",
        doorway.certificate.display()
    );
    assert_eq!(doorway.told()?, Some(doorway.line(None, CertificateState::Unfit(lacking))));
    doorway.rig.home.remove("door.pem")?;
    let gone = doorway.told()?.ok_or("a line")?;
    assert!(
        matches!(&gone.state, CertificateState::Unfit(cause) if cause.ends_with(": give a PEM file that sift may read")),
        "{gone:?}"
    );
    assert_eq!(gone.ends, None);
    Ok(())
}

#[test]
fn a_home_without_a_door_on_the_network_or_without_a_certificate_has_no_such_line() -> Tested {
    let doorway = Doorway::showing(&papers(1, NOW))?;
    let config = doorway.rig.home.read()?;
    doorway.rig.home.write(&Config { listen: None, ..config.clone() })?;
    assert_eq!(doorway.told()?, None);
    doorway.rig.home.write(&Config { certificate: None, key: None, ..config })?;
    assert_eq!(doorway.told()?, None);
    Ok(())
}
