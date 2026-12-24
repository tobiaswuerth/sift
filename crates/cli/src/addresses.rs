use sift_engine::config::MASKED;
use sift_engine::fault::Fault;

fn hosting(host: &str) -> bool {
    let numbered = host.strip_prefix('[').and_then(|host| host.strip_suffix(']'));
    let foreign = |letter: char| letter.is_whitespace() || "/@[]".contains(letter);
    let named = numbered.unwrap_or(host);
    !named.is_empty() && !named.contains(foreign) && (numbered.is_some() || !named.contains(':'))
}

fn port(given: &str) -> Result<u16, Fault> {
    let shown = given.rsplit_once('@').map_or_else(|| given.to_owned(), |(_, rest)| format!("{MASKED}@{rest}"));
    let unreadable =
        |cause: &str| Fault::Refused(format!("`{shown}` is no address: write HOST:PORT, as 127.0.0.1:7461{cause}"));
    let (_, port) = given.rsplit_once(':').filter(|(host, _)| hosting(host)).ok_or_else(|| unreadable(""))?;
    port.parse::<u16>().map_err(|error| unreadable(&format!(" ({error})")))
}

pub(crate) fn check_address(given: &str) -> Result<(), Fault> {
    port(given).map(drop)
}

pub(crate) fn check_far(given: &str) -> Result<(), Fault> {
    if port(given)? == 0 {
        let why = "names the port 0, at which nobody answers: give the port that the other machine shows";
        return Err(Fault::Refused(format!("`{given}` {why}")));
    }
    Ok(())
}
