use std::path::Path;

use sift_model::libraries::ModelRoute;

use crate::session::Breakdown;

const NOT_THERE: &str = "it is not there: `sift setup` brings the libraries of a route";

pub fn check_provider(route: ModelRoute, folder: &Path) -> Result<(), Breakdown> {
    let Some(provider) = route.provider() else { return Ok(()) };
    let path = folder.join(provider);
    if path.is_file() { Ok(()) } else { Err(Breakdown::Library { path, cause: NOT_THERE.to_owned() }) }
}
