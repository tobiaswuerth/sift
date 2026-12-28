use std::collections::BTreeMap;

use crate::hosting::MOST_PRICES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FormWeight {
    Weighed(u64),
    Shared(u64),
    Refused,
    Beyond { free: u64, had: u64, offered: u64 },
}

#[derive(Clone, Copy)]
pub(crate) struct DeviceOffer {
    pub(crate) room: u64,
    pub(crate) budget: u64,
}

impl FormWeight {
    const fn offered(self, offer: &DeviceOffer) -> Self {
        match self {
            Self::Beyond { free, had, .. } => {
                Self::Beyond { free, had, offered: if offer.room >= had { offer.budget } else { u64::MAX } }
            }
            Self::Weighed(_) | Self::Shared(_) | Self::Refused => self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ListedForm {
    size: u32,
    told: u64,
    seen: Option<FormWeight>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FormWeights {
    forms: Vec<ListedForm>,
}

impl FormWeights {
    pub(crate) fn list(&mut self, told: BTreeMap<u32, u64>) {
        let listed = |(size, bytes)| ListedForm { size, told: bytes, seen: self.seen(size) };
        self.forms = told.into_iter().map(listed).collect();
        self.forms.truncate(MOST_PRICES);
    }

    fn form(&self, size: u32) -> Option<&ListedForm> {
        self.forms.iter().find(|form| form.size == size)
    }

    fn seen(&self, size: u32) -> Option<FormWeight> {
        self.form(size)?.seen
    }

    pub(crate) fn told(&self, size: u32) -> u64 {
        self.form(size).map_or(0, |form| form.told)
    }

    pub(crate) fn bytes(&self, size: u32) -> u64 {
        match self.seen(size) {
            Some(FormWeight::Weighed(bytes) | FormWeight::Shared(bytes)) => bytes,
            Some(FormWeight::Refused) => u64::MAX,
            Some(FormWeight::Beyond { free, offered, .. }) => free.saturating_add(1).min(offered).max(self.told(size)),
            None => self.told(size),
        }
    }

    pub(crate) fn weighed(&self, size: u32) -> bool {
        matches!(self.seen(size), Some(FormWeight::Weighed(_)))
    }

    pub(crate) fn weigh(&mut self, size: u32, weight: FormWeight) {
        if let Some(form) = self.forms.iter_mut().find(|form| form.size == size) {
            form.seen = Some(weight);
        }
    }

    pub(crate) fn refused(&self) -> u64 {
        let refused = self.forms.iter().filter(|form| form.seen == Some(FormWeight::Refused));
        refused.map(|form| form.told).max().unwrap_or(0)
    }

    pub(crate) fn exceed(&mut self, free: u64, beside: u64) {
        let beyond = FormWeight::Beyond { free, had: free.saturating_sub(beside), offered: u64::MAX };
        let refused = self.forms.iter_mut().filter(|form| form.seen == Some(FormWeight::Refused));
        refused.for_each(|form| form.seen = Some(beyond));
    }

    pub(crate) fn offer(&mut self, offer: &DeviceOffer, lodged: Option<u32>) {
        let open = self.forms.iter_mut().filter(|form| lodged != Some(form.size));
        open.for_each(|form| form.seen = form.seen.map(|weight| weight.offered(offer)));
    }
}
