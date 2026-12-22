use std::path::{PathBuf, absolute};

use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_fetch::fetch::PACKAGES;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, Dial, STALL_PATIENCE, Wish, brought};
use sift_fetch::progress::Onlooker;
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_model::unfit::Unfit;

const MOST_PACKAGE_NAME: usize = 128;
const NO_FOLDER: &str = "and no folder of that name is here";

pub struct Offering<'a> {
    pub entries: &'a [Provided],
    pub dial: Dial<'a>,
    pub onlooker: &'a mut dyn Onlooker,
}

fn plain(text: &str) -> bool {
    let lettered = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '.');
    (1..=MOST_PACKAGE_NAME).contains(&text.len())
        && text.chars().all(lettered)
        && text.chars().any(char::is_alphanumeric)
}

fn unbrought(fault: Unfetched) -> Fault {
    let unlisted = matches!(&fault, Unfetched::Unfit(Unfit::Unlisted { .. }));
    if unlisted { Fault::Refused(format!("{fault}, {NO_FOLDER}")) } else { Fault::failed(fault) }
}

pub fn package(home: &Home, written: PathBuf, kind: Purpose, offering: &mut Offering<'_>) -> Result<PathBuf, Fault> {
    let named = written.to_str().filter(|text| plain(text) && !written.is_dir()).map(str::to_owned);
    let Some(name) = named else { return absolute(written).map_err(Fault::refused) };
    let packages = home.folder.join(PACKAGES);
    let bringing = Bringing {
        files: home.files.as_ref(),
        clock: home.clock.as_ref(),
        packages: &packages,
        dial: offering.dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
    };
    let wish = Wish { entries: offering.entries, name: &name, kind: Some(kind) };
    brought(&bringing, &wish, offering.onlooker).map_err(unbrought)
}
