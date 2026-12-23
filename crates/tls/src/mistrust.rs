use std::fmt;
use std::path::PathBuf;

pub const NO_AUTHORITY: &str = "holds no certificate in PEM: give the certificate that vouches for the other side's";
pub const NO_CERTIFICATE: &str = "holds no certificate in PEM: give the certificate file, with its chain if it has one";
pub const NO_KEY: &str = "holds no private key in PEM: give the key that belongs to the certificate";
pub const OTHER_KEY: &str = "holds a key that does not belong to the certificate: give the two that were made together";
pub const UNDATED: &str =
    "holds a certificate that does not say from when until when it is valid: give the door a new one";
pub const UNUSABLE_KEY: &str = "holds a key of a kind TLS cannot sign with: give an RSA, ECDSA or Ed25519 key";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blemish {
    Expired,
    Misnamed,
    Authority,
}

impl fmt::Display for Blemish {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(match self {
            Self::Expired => "has expired",
            Self::Misnamed => "is for another name",
            Self::Authority => "is a certificate authority's own, which cannot stand for a server",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mistrust {
    Unfit { file: PathBuf, lack: String },
    Rootless(String),
    Unnamed(String),
    Unvouched(String),
    Blemished(Blemish),
    Plain,
    Closed,
    Outdated,
    Broken(String),
}

impl fmt::Display for Mistrust {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unfit { file, lack } => write!(shown, "{} {lack}", file.display()),
            Self::Rootless(why) => write!(shown, "this machine's store of trusted certificates gave none ({why})"),
            Self::Unnamed(address) => {
                write!(shown, "`{address}` names no host a certificate can be checked against")
            }
            Self::Unvouched(why) => {
                write!(shown, "the certificate it shows is not vouched for by a trusted one ({why})")
            }
            Self::Blemished(blemish) => write!(shown, "the certificate it shows {blemish}"),
            Self::Plain => shown.write_str("it does not speak TLS"),
            Self::Closed => shown.write_str("it closed the connection during the TLS greeting"),
            Self::Outdated => shown.write_str("it has no TLS 1.3"),
            Self::Broken(why) => write!(shown, "the TLS greeting failed: {why}"),
        }
    }
}

impl std::error::Error for Mistrust {}
