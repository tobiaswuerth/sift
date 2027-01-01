use crate::ledger::admits;
use crate::lodgings::{Lodgings, QuartersAt};
use crate::reckoning::{Directive, due};
use crate::situation::{Situation, Standings};

fn admitted_after(lodgings: &Lodgings, load: Directive, leaving: &[Directive]) -> bool {
    let Directive::Load { hosting, size } = load else { return true };
    let freed = leaving.iter().map(|one| lodgings.bytes(one.hosting())).fold(0, u64::saturating_add);
    let claimant = |lodging: &QuartersAt<'_>| lodging.hosting == hosting;
    let bytes = lodgings.quarters().find(claimant).map(|lodging| lodging.quarters.weights.bytes(size));
    let ledger = lodgings.ledgers().devices.get(&hosting.device);
    ledger.zip(bytes).is_some_and(|(ledger, bytes)| admits(ledger, bytes, freed))
}

fn without_vain_leaves(lodgings: &Lodgings, situation: &Situation, asked: &[Directive]) -> Vec<Directive> {
    let loads = |one: &Directive| matches!(one, Directive::Load { .. });
    let carried = asked.split_inclusive(loads).flat_map(|claim| match claim.split_last() {
        Some((load, leaving))
            if situation.pressing.contains(&load.hosting().model) && !admitted_after(lodgings, *load, leaving) =>
        {
            std::slice::from_ref(load)
        }
        Some(_) | None => claim,
    });
    carried.copied().collect()
}

pub(crate) fn claims(lodgings: &Lodgings, situation: &Situation, standings: &Standings) -> Vec<Directive> {
    without_vain_leaves(lodgings, situation, &due(situation, standings))
}
