use std::collections::{BTreeMap, BTreeSet};

use sift_engine::fault::Fault;
use sift_model::gpu::gigabytes;
use sift_model::libraries::{Libraries, ModelRoute, Needed, Wheel};
use sift_model::offered::Provided;
use sift_model::supplied::HERE;
use sift_serve::wire::setup::{LicenceShown, SetupStep};

use crate::named::{Offering, licence_text};
use crate::setup::directions::Supplies;
use crate::setup::surroundings::Surroundings;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LicenceFile {
    route: ModelRoute,
    text: Needed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Consent<'a> {
    pub(crate) name: &'a str,
    publisher: &'a str,
    page: String,
    remark: Option<&'a str>,
    packed: Option<LicenceFile>,
    pub(crate) mark: Option<&'a str>,
}

impl<'a> Consent<'a> {
    fn to_package(entry: &'a Provided) -> Self {
        let Provided { licence: name, .. } = entry;
        Self { name, publisher: entry.publisher(), page: entry.page(), remark: None, packed: None, mark: None }
    }

    fn to_wheel(route: ModelRoute, wheel: &'a Wheel) -> Self {
        let text = wheel.text().map(|library| Needed { address: wheel.address, whole: wheel.length, library });
        Self {
            name: wheel.terms.name,
            publisher: wheel.terms.publisher,
            page: wheel.terms.page.to_owned(),
            remark: wheel.terms.remark,
            packed: text.map(|text| LicenceFile { route, text }),
            mark: Some(text.map_or(wheel.address, |text| text.library.digest)),
        }
    }

    pub(crate) fn to_libraries(libraries: &'a Libraries) -> Vec<Self> {
        libraries.wheels.iter().map(|wheel| Self::to_wheel(libraries.route, wheel)).collect()
    }

    fn known(offering: &Offering<'a>) -> Vec<Self> {
        let tables = offering.libraries.iter().filter(|libraries| libraries.system == HERE);
        offering.entries.iter().map(Self::to_package).chain(tables.flat_map(Self::to_libraries)).collect()
    }

    pub(crate) fn shown(&self) -> LicenceShown<'_> {
        let Self { name, publisher, page, remark, packed, .. } = self;
        LicenceShown { name, publisher, page, package: packed.as_ref().map(|held| held.text.address), remark: *remark }
    }

    fn told(&self) -> String {
        let Self { name, publisher, page, .. } = self;
        let package = self.packed.as_ref().map(|held| format!("; its package {}", held.text.address));
        let remark = self.remark.map(|remark| format!("\n    {remark}."));
        format!("  {name}, by {publisher}: {page}{}{}", package.unwrap_or_default(), remark.unwrap_or_default())
    }

    fn text(&self, around: &mut Surroundings<'_>) -> Result<Option<String>, Fault> {
        let Some(LicenceFile { route, text }) = self.packed.as_ref() else { return Ok(None) };
        licence_text(around.home, *route, *text, &mut around.offering).map(Some).map_err(Fault::failed)
    }

    fn agreed(&self, around: &mut Surroundings<'_>) -> Result<bool, Fault> {
        loop {
            match around.console.ask(&format!("Accept the licence {}? yes, no or show", self.name), "no")?.as_str() {
                "yes" | "y" => return Ok(true),
                "no" | "n" => return Ok(false),
                "show" | "s" => {
                    let shown = self.text(around).map_or_else(
                        |fault| format!("  {fault}"),
                        |text| text.unwrap_or_else(|| format!("  Its text is the page {}", self.page)),
                    );
                    around.console.say(&shown)?;
                }
                _ => around.console.say("  Write yes, no or show.")?,
            }
        }
    }
}

fn unknown(known: &[Consent<'_>], name: &str) -> Fault {
    let names: BTreeSet<&str> = known.iter().map(|consent| consent.name).collect();
    let names = names.into_iter().collect::<Vec<_>>().join(", ");
    Fault::Refused(format!("nothing that sift downloads has the licence `{name}`: give one of {names}"))
}

pub(crate) fn accepted(
    offering: &Offering<'_>,
    written: &[String],
    kept: &BTreeMap<String, String>,
) -> Result<BTreeSet<String>, Fault> {
    let known = Consent::known(offering);
    let agreed = known.iter().filter(|consent| consent.mark.is_some());
    let agreed = agreed.filter(|consent| kept.get(consent.name).map(String::as_str) == consent.mark);
    let mut accepted: BTreeSet<String> = agreed.map(|consent| consent.name.to_owned()).collect();
    for name in written {
        let found = known.iter().find(|consent| consent.name.eq_ignore_ascii_case(name));
        accepted.insert(found.ok_or_else(|| unknown(&known, name))?.name.to_owned());
    }
    Ok(accepted)
}

pub(crate) fn show(around: &mut Surroundings<'_>, name: &str) -> Result<(), Fault> {
    let known = Consent::known(&around.offering);
    let consent = known.iter().find(|consent| consent.name.eq_ignore_ascii_case(name));
    let consent = consent.ok_or_else(|| unknown(&known, name))?;
    let text = consent.text(around)?;
    if let Some(text) = text.as_deref().filter(|_| around.console.attended) {
        around.console.say(text)?;
    }
    around.console.tell(&SetupStep::Licence { licence: consent.shown(), text: text.as_deref() })
}

pub(crate) struct Downloads<'a> {
    pub(crate) packages: Vec<&'a Provided>,
    pub(crate) supplies: Option<Supplies<'a>>,
}

impl<'a> Downloads<'a> {
    fn consents(&self) -> BTreeMap<&'a str, Consent<'a>> {
        let packages = self.packages.iter().map(|entry| Consent::to_package(entry));
        let libraries = self.supplies.iter().flat_map(|supplies| Consent::to_libraries(supplies.libraries));
        packages.chain(libraries).map(|consent| (consent.name, consent)).collect()
    }

    pub(crate) fn ask(&self, around: &mut Surroundings<'_>, accepted: &mut BTreeSet<String>) -> Result<(), Fault> {
        if !self.packages.is_empty() || self.supplies.is_some() {
            around.console.say("\nTo be downloaded:")?;
        }
        if let Some(supplies) = &self.supplies {
            let (route, size, disk) = (supplies.route().word(), supplies.bytes(), supplies.disk());
            let (size, disk) = (gigabytes(size), gigabytes(disk));
            around.console.say(&format!("  the libraries of {route}: {size}, {disk} on the disk, under"))?;
            for consent in Consent::to_libraries(supplies.libraries) {
                around.console.say(&format!("  {}", consent.told()))?;
            }
        }
        for entry in &self.packages {
            let (size, publisher, page) = (gigabytes(entry.length()), entry.publisher(), entry.page());
            let Provided { name, licence, .. } = entry;
            around.console.say(&format!("  {name}: {size} from {publisher}, licence {licence}, {page}"))?;
        }
        for (name, consent) in self.consents() {
            if !accepted.contains(name) && consent.agreed(around)? {
                accepted.insert(name.to_owned());
            }
        }
        Ok(())
    }
}
