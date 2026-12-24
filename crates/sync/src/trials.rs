use sift_convert::{Allotment, ConvertFault, ConverterKind};
use sift_core::time::millis;
use sift_store::catalog::Trial;
use sift_store::manifest::Conversion;

use crate::work::FetchKind;

pub(crate) fn conversion(kind: &ConverterKind) -> Conversion {
    Conversion { name: kind.name.clone(), version: kind.version }
}

pub(crate) const fn passes(fault: &ConvertFault) -> bool {
    matches!(fault, ConvertFault::Unreachable(_) | ConvertFault::Untaken(_) | ConvertFault::Changed(_))
}

pub(crate) fn trial(target: &FetchKind, faults: &[ConvertFault]) -> Option<Trial> {
    let FetchKind::Converted { kind, converter, .. } = target else { return None };
    if faults.iter().any(passes) {
        return None;
    }
    let Allotment { memory, patience } = converter.allotment();
    let ended = faults.iter().any(|fault| matches!(fault.root(), ConvertFault::Ended(_)));
    let late = faults.iter().any(|fault| matches!(fault.root(), ConvertFault::Late(_)));
    Some(Trial { converter: conversion(kind), memory: ended.then_some(memory), millis: late.then(|| millis(patience)) })
}

pub(crate) fn stands(trial: Option<&Trial>, target: &FetchKind) -> bool {
    match (trial, target.kind()) {
        (Some(trial), Some(kind)) => trial.converter == conversion(kind) && !raised(trial, target),
        (trial, kind) => trial.is_none() && kind.is_none(),
    }
}

pub(crate) fn raised(trial: &Trial, target: &FetchKind) -> bool {
    let FetchKind::Converted { converter, .. } = target else { return false };
    let Allotment { memory, patience } = converter.allotment();
    trial.memory.is_some_and(|spent| memory > spent) || trial.millis.is_some_and(|spent| millis(patience) > spent)
}
