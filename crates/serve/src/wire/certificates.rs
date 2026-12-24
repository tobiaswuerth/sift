use sift_engine::certificate::WARNED_DAYS;
use sift_engine::reply::{CertificateState, CertificateStatus};

use crate::wire::bodies::CertificateBody;

const SAID_SOUND: &str = "sound";
const SAID_EARLY: &str = "is not valid yet, so callers refuse the door until it begins: check the clock of this \
                          machine, or put a certificate that is valid now and its key in the place of these files";
const RENEWED: &str = "put a new certificate and its key in the place of these files, and the door shows it without a \
                       restart";
const SAID_ENDED: &str = "has ended, so callers refuse the door: put a new certificate and its key in the place of \
                          these files, and the door shows it without a restart";

fn said_ending() -> String {
    format!("ends within {WARNED_DAYS} days: {RENEWED}")
}

pub(super) fn vouching(certificate: &CertificateStatus) -> CertificateBody {
    let state = match &certificate.state {
        CertificateState::Sound => SAID_SOUND.to_owned(),
        CertificateState::Early => SAID_EARLY.to_owned(),
        CertificateState::Ending => said_ending(),
        CertificateState::Ended => SAID_ENDED.to_owned(),
        CertificateState::Unfit(reason) => reason.clone(),
    };
    let CertificateStatus { file, begins, ends, .. } = certificate.clone();
    CertificateBody { file, begins, ends, state }
}

pub(super) fn vouched(body: CertificateBody) -> CertificateStatus {
    let state = match body.state.as_str() {
        SAID_SOUND => CertificateState::Sound,
        SAID_EARLY => CertificateState::Early,
        SAID_ENDED => CertificateState::Ended,
        said if said == said_ending() => CertificateState::Ending,
        reason => CertificateState::Unfit(reason.to_owned()),
    };
    CertificateStatus { file: body.file, begins: body.begins, ends: body.ends, state }
}
