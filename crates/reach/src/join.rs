use sift_tls::mistrust::Mistrust;
use sift_tls::trust::{Trusted, broken, server_name};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

pub(crate) async fn joined(
    stream: TcpStream,
    trusted: &Trusted,
    address: &str,
) -> Result<impl AsyncRead + AsyncWrite + Unpin + Send + use<>, Mistrust> {
    let host = server_name(address)?;
    let greeted = TlsConnector::from(trusted.config()).connect(host, stream).await;
    greeted.map_err(|error| broken(&error))
}
