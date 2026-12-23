use sift_convert::{Allotment, ConvertFault, ConverterKind};
use sift_core::time::millis;
use sift_store::catalog::{Exhausted, Trial};
use sift_store::manifest::Conversion;

use crate::work::FetchKind;

pub(crate) fn conversion(kind: &ConverterKind) -> Conversion {
    Conversion { name: kind.name.clone(), version: kind.version }
}

pub(crate) fn trial(target: &FetchKind, fault: &ConvertFault) -> Option<Trial> {
    let FetchKind::Converted { kind, converter, .. } = target else { return None };
    let exhausted = match fault {
        ConvertFault::Ended(_) => Some(Exhausted::Memory { bytes: converter.allotment().memory }),
        ConvertFault::Late(patience) => Some(Exhausted::Patience { millis: millis(*patience) }),
        ConvertFault::Refused(_) => None,
        ConvertFault::Unreachable(_) => return None,
    };
    Some(Trial { converter: conversion(kind), exhausted })
}

pub(crate) fn stands(trial: Option<&Trial>, target: &FetchKind) -> bool {
    match (trial, target) {
        (Some(trial), FetchKind::Converted { kind, converter, .. }) => {
            let raised = trial.exhausted.is_some_and(|exhausted| raised(exhausted, converter.allotment()));
            trial.converter == conversion(kind) && !raised
        }
        (trial, _) => trial.is_none() && target.kind().is_none(),
    }
}

fn raised(exhausted: Exhausted, now: Allotment) -> bool {
    match exhausted {
        Exhausted::Memory { bytes } => now.memory > bytes,
        Exhausted::Patience { millis: waited } => millis(now.patience) > waited,
    }
}
