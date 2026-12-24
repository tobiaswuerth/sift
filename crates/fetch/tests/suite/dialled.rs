use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_fetch::https::Https;
use sift_fetch::transport::Hurdle;
use sift_reach::dial::Dialer;
use sift_reach::network::Network;
use sift_testkit::clock::Still;
use sift_tls::trust::Trusted;

use crate::support::Tried;
use crate::wire::{AGENT, papers_for, unreached};

#[derive(Default)]
struct Roads {
    asked: Mutex<Vec<String>>,
}

impl Network for Roads {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        locked(&self.asked).push(address.to_owned());
        Ok(vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 9))])
    }

    fn connect(&self, place: &SocketAddr, most: Duration) -> io::Result<TcpStream> {
        locked(&self.asked).push(format!("{place} for {} s", most.as_secs()));
        Err(io::Error::other("the road is closed"))
    }
}

#[test]
fn a_host_is_dialled_at_the_port_of_https_unless_its_address_names_one_and_for_ten_seconds() -> Tried<()> {
    let roads = Arc::new(Roads::default());
    let papers = papers_for("127.0.0.1", 1);
    let trusted = Trusted::read(papers.certificate.as_bytes(), Path::new("authority.pem"))?;
    let client = Https::through(Dialer::new(Arc::<Roads>::clone(&roads), Arc::new(Still::default())), trusted, AGENT);
    for address in
        ["https://example.org/a", "https://example.org:8443/a", "https://[2001:db8::1]/a", "https://[::1]:7/a"]
    {
        let cause = unreached(&client, address).map(|unreached| (unreached.hurdle, unreached.cause));
        assert_eq!(cause, Some((Hurdle::Network, "no connection was made: the road is closed".to_owned())));
    }
    let named = ["example.org:443", "127.0.0.1:9 for 10 s", "example.org:8443", "127.0.0.1:9 for 10 s"];
    let numbered = ["[2001:db8::1]:443 for 10 s", "[::1]:7 for 10 s"];
    assert_eq!(*locked(&roads.asked), [named.as_slice(), &numbered].concat());
    Ok(())
}
