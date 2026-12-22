use std::fmt;
use std::path::PathBuf;

pub const NO_AUTHORITY: &str =
    "holds no certificate in PEM: give the certificate the other side shows, or its authority";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mistrust {
    Unfit { file: PathBuf, lack: String },
    Rootless(String),
    Unnamed(String),
    Unvouched(String),
    Plain,
    Outdated,
    Broken(String),
}

impl fmt::Display for Mistrust {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unfit { file, lack } => write!(shown, "{} {lack}", file.display()),
            Self::Rootless(why) => write!(
                shown,
                "this machine's store of trusted certificates gave none ({why}): without one no server can be trusted"
            ),
            Self::Unnamed(address) => {
                write!(shown, "`{address}` names no host a certificate can be checked against: write host:port")
            }
            Self::Unvouched(why) => write!(
                shown,
                "the certificate it shows is not vouched for by a trusted one ({why}): trust the certificate it \
                 shows, or its authority"
            ),
            Self::Plain => shown.write_str("it does not speak TLS: give it a certificate and a key"),
            Self::Outdated => shown.write_str("it has no TLS 1.3: bring it up to date"),
            Self::Broken(why) => write!(shown, "the TLS greeting failed: {why}"),
        }
    }
}

impl std::error::Error for Mistrust {}
