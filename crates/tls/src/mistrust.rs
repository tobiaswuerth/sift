use std::fmt;
use std::path::PathBuf;

pub const NO_AUTHORITY: &str = "holds no certificate in PEM: give the certificate that vouches for the other side's";
pub const NO_CERTIFICATE: &str = "holds no certificate in PEM: give the certificate file, with its chain if it has one";
pub const NO_KEY: &str = "holds no private key in PEM: give the key that belongs to the certificate";
pub const OTHER_KEY: &str = "holds a key that does not belong to the certificate: give the two that were made together";
pub const UNDATED: &str =
    "holds a certificate that does not say from when until when it is valid: give the door a new one";
pub const UNREAD_CERTIFICATE: &str =
    "holds a certificate that cannot be read: copy the file anew, or have it issued anew with the server's names in it";
pub const MISORDERED: &str = "holds the certificate of the key behind another one: the server's own certificate comes \
                              first, and the key is that one's";
pub const LOCKED_KEY: &str = "holds a key that is locked with a passphrase: give the key without one";
pub const UNUSABLE_KEY: &str = "holds a key of a kind TLS cannot sign with: give an RSA, ECDSA or Ed25519 key";

const NAME_IT: &str = ": name the certificate that vouches for it with `--certificate FILE`, its authority's or, where it \
                       signed itself, its own";
const OWN_CERTIFICATE: &str =
    ": its operator gives it a certificate of its own, issued by that authority or signed by itself without CA:TRUE";
const NEW_CERTIFICATE: &str = ": its operator gives it a new one";
const SERVERS_CERTIFICATE: &str = ": its operator gives it one that is made to identify a server";
const RIGHT_CLOCK: &str = ": set the clock of this machine right, or wait until the certificate begins";
const BY_ITS_NAME: &str = ": call it by a name its certificate holds, or have it given a certificate for this name";
const GIVE_IT_ONE: &str = ": its operator gives a sift door a certificate and a key with `sift door`, and starts a model \
                           worker of this version with `--certificate` and `--key`";
const UP_TO_DATE: &str = ": its operator brings it up to date";
const AGAIN: &str = ": try again";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blemish {
    Expired,
    Early,
    Misnamed,
    Authority,
    Aimless,
}

impl fmt::Display for Blemish {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(match self {
            Self::Expired => "has expired",
            Self::Early => "is not valid yet",
            Self::Misnamed => "is for another name",
            Self::Authority => "is a certificate authority's own, which cannot stand for a server",
            Self::Aimless => "is not made for a server",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lapse {
    Plain,
    Closed,
    Late,
    Outdated,
}

impl fmt::Display for Lapse {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(match self {
            Self::Plain => "it does not speak TLS",
            Self::Closed => "it closed the connection during the TLS greeting",
            Self::Late => "it did not finish the TLS greeting in time",
            Self::Outdated => "it has no TLS 1.3",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mistrust {
    Unfit { file: PathBuf, lack: String },
    Unread(String),
    Rootless(String),
    Unnamed(String),
    Unvouched(String),
    Blemished(Blemish),
    Lapsed(Lapse),
    Broken(String),
}

impl fmt::Display for Mistrust {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unfit { file, lack } => write!(shown, "{} {lack}", file.display()),
            Self::Unread(why) => write!(shown, "{why}: give a PEM file that sift may read"),
            Self::Rootless(why) => write!(shown, "this machine's store of trusted certificates gave none ({why})"),
            Self::Unnamed(address) => {
                write!(shown, "`{address}` names no host a certificate can be checked against")
            }
            Self::Unvouched(why) => {
                write!(shown, "the certificate it shows is not vouched for by a trusted one ({why})")
            }
            Self::Blemished(blemish) => write!(shown, "the certificate it shows {blemish}"),
            Self::Lapsed(lapse) => write!(shown, "{lapse}"),
            Self::Broken(why) => write!(shown, "the TLS greeting failed: {why}"),
        }
    }
}

impl std::error::Error for Mistrust {}

impl Mistrust {
    #[must_use]
    pub const fn advice(&self) -> &'static str {
        match self {
            Self::Unvouched(_) | Self::Rootless(_) => NAME_IT,
            Self::Blemished(Blemish::Authority) => OWN_CERTIFICATE,
            Self::Blemished(Blemish::Aimless) => SERVERS_CERTIFICATE,
            Self::Blemished(Blemish::Expired) => NEW_CERTIFICATE,
            Self::Blemished(Blemish::Early) => RIGHT_CLOCK,
            Self::Blemished(Blemish::Misnamed) => BY_ITS_NAME,
            Self::Lapsed(Lapse::Plain) => GIVE_IT_ONE,
            Self::Lapsed(Lapse::Outdated) => UP_TO_DATE,
            Self::Lapsed(Lapse::Closed | Lapse::Late) => AGAIN,
            Self::Unnamed(_) | Self::Unfit { .. } | Self::Unread(_) | Self::Broken(_) => "",
        }
    }
}
