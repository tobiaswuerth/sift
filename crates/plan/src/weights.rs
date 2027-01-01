use std::collections::BTreeMap;

use crate::hosting::MOST_PRICES;
use crate::ledger::{DeviceRoom, FormRoom, RoomLacking};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FormWeight {
    Weighed(u64),
    Shared(u64),
    Refused { again: bool },
    Beyond { free: u64, had: u64, offered: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StayRead {
    NotFitting,
    Fitting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StayShown {
    read: StayRead,
    mark: Option<FitMark>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShortStay {
    pub(crate) before: Option<u64>,
    pub(crate) missing: u64,
    pub(crate) shown: StayShown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StayEnd {
    Forgotten,
    ShortAlone(ShortStay),
    ShortBeside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AskedNext {
    Beside,
    Alone { offered: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FitMark {
    Unread { before: u64, missing: u64, read: StayRead },
    Noted { needs: u64, free: u64, read: StayRead },
    Confirmed { needs: u64, free: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ListedForm {
    size: u32,
    told: u64,
    seen: Option<FormWeight>,
    asked: AskedNext,
    mark: Option<FitMark>,
}

const fn never_fitted(mark: Option<FitMark>) -> bool {
    match mark {
        Some(FitMark::Unread { read, .. } | FitMark::Noted { read, .. }) => matches!(read, StayRead::NotFitting),
        Some(FitMark::Confirmed { .. }) => true,
        None => false,
    }
}

impl ListedForm {
    const fn offered(&self, room: DeviceRoom) -> Self {
        let seen = match self.seen {
            Some(FormWeight::Weighed(bytes) | FormWeight::Shared(bytes)) if bytes > room.budget() => None,
            Some(FormWeight::Beyond { free, had, .. }) => {
                let offered = if room.free >= had { room.budget() } else { u64::MAX };
                Some(FormWeight::Beyond { free, had, offered })
            }
            Some(FormWeight::Weighed(_) | FormWeight::Shared(_) | FormWeight::Refused { .. }) | None => self.seen,
        };
        let asked = match self.asked {
            AskedNext::Alone { .. } => AskedNext::Alone { offered: room.budget() },
            AskedNext::Beside => AskedNext::Beside,
        };
        Self { seen, asked, ..*self }
    }

    fn weight(&self) -> u64 {
        match (self.asked, self.seen) {
            (_, Some(FormWeight::Refused { .. })) => u64::MAX,
            (AskedNext::Alone { offered }, _) => offered.max(self.told),
            (AskedNext::Beside, Some(FormWeight::Weighed(bytes) | FormWeight::Shared(bytes))) => bytes,
            (AskedNext::Beside, Some(FormWeight::Beyond { free, offered, .. })) => {
                free.saturating_add(1).min(offered).max(self.told)
            }
            (AskedNext::Beside, None) => self.told,
        }
    }

    const fn forget(&mut self) {
        self.asked = AskedNext::Beside;
        self.mark = None;
    }

    fn end_alone(&mut self, stay: ShortStay) {
        let ShortStay { before, missing, shown } = stay;
        self.asked = AskedNext::Alone { offered: u64::MAX };
        let unread = FitMark::Unread { before: before.unwrap_or(0), missing, read: shown.read };
        let confirmed = |free: u64| FitMark::Confirmed { needs: free.saturating_add(missing), free };
        self.mark = Some(before.filter(|_| never_fitted(shown.mark)).map_or(unread, confirmed));
    }

    const fn barred(&self) -> Option<RoomLacking> {
        match self.mark {
            Some(FitMark::Noted { needs, free, .. } | FitMark::Confirmed { needs, free }) if free < needs => {
                Some(RoomLacking { needs, free })
            }
            Some(FitMark::Unread { .. } | FitMark::Noted { .. } | FitMark::Confirmed { .. }) | None => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FormWeights {
    forms: Vec<ListedForm>,
}

pub(crate) fn end_stay(weights: &mut FormWeights, size: u32, stay_end: StayEnd) {
    for form in weights.forms.iter_mut().filter(|form| form.size == size) {
        match stay_end {
            StayEnd::Forgotten => form.forget(),
            StayEnd::ShortAlone(stay) => form.end_alone(stay),
            StayEnd::ShortBeside => form.asked = AskedNext::Alone { offered: u64::MAX },
        }
    }
}

pub(crate) fn refuse(weights: &mut FormWeights, size: u32) {
    let again = matches!(weights.seen(size), Some(FormWeight::Beyond { .. }));
    weights.weigh(size, FormWeight::Refused { again });
}

pub(crate) fn read_marks(weights: &mut FormWeights, free: u64, lodged: Option<u32>) {
    let read = |mark| match mark {
        FitMark::Unread { before, missing, read } => {
            FitMark::Noted { needs: free.saturating_add(missing).min(before), free, read }
        }
        FitMark::Noted { needs, read, .. } => FitMark::Noted { needs, free, read },
        FitMark::Confirmed { needs, .. } => FitMark::Confirmed { needs, free },
    };
    let open = weights.forms.iter_mut().filter(|form| lodged != Some(form.size));
    open.for_each(|form| form.mark = form.mark.map(read));
}

pub(crate) fn forget_marks(weights: &mut FormWeights, lodged: Option<u32>) {
    for form in &mut weights.forms {
        if lodged == Some(form.size) { form.mark = None } else { form.forget() }
    }
}

pub(crate) fn forget_notes(weights: &mut FormWeights) {
    let confirmed = |mark: &FitMark| matches!(mark, FitMark::Confirmed { .. });
    weights.forms.iter_mut().for_each(|form| form.mark = form.mark.filter(confirmed));
}

pub(crate) fn measured_or_told(weights: &FormWeights, size: u32) -> u64 {
    let held = |form: &ListedForm| match form.seen {
        Some(FormWeight::Weighed(bytes) | FormWeight::Shared(bytes)) => bytes,
        Some(FormWeight::Refused { .. } | FormWeight::Beyond { .. }) | None => form.told,
    };
    weights.form(size).map_or(0, held)
}

pub(crate) fn find_fitting(weights: &mut FormWeights, size: u32) {
    weights.forms.iter_mut().filter(|form| form.size == size).for_each(ListedForm::forget);
}

pub(crate) fn shown(weights: &FormWeights, size: u32, read: StayRead) -> StayShown {
    StayShown { read, mark: weights.form(size).and_then(|form| form.mark) }
}

pub(crate) fn asked_alone(weights: &FormWeights, size: u32) -> bool {
    weights.form(size).is_some_and(|form| matches!(form.asked, AskedNext::Alone { .. }))
}

pub(crate) fn room_for(weights: &FormWeights, size: u32, room: DeviceRoom) -> FormRoom {
    let Some(form) = weights.form(size) else { return FormRoom::Enough };
    if matches!(form.mark, Some(FitMark::Confirmed { needs, .. }) if needs > room.total) {
        return FormRoom::Never;
    }
    if let Some(lacking) = form.barred() {
        return FormRoom::Barred(lacking);
    }
    let weight = form.offered(room).weight();
    let unread =
        matches!(form.seen, Some(FormWeight::Refused { .. })) || matches!(form.mark, Some(FitMark::Unread { .. }));
    if unread || weight <= room.budget() {
        return FormRoom::Enough;
    }
    let least = form.told.saturating_add(room.tenth());
    let alone = if let Some(FormWeight::Beyond { had, .. }) = form.seen { had.max(least) } else { u64::MAX };
    FormRoom::Short(RoomLacking { needs: weight.saturating_add(room.tenth()).min(alone), free: room.free })
}

impl FormWeights {
    pub(crate) fn list(&mut self, told: BTreeMap<u32, u64>) {
        let anew = |size, bytes| ListedForm { size, told: bytes, seen: None, asked: AskedNext::Beside, mark: None };
        let listed = |(size, bytes)| {
            self.form(size).map_or_else(|| anew(size, bytes), |form| ListedForm { told: bytes, ..*form })
        };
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
        let waits = |form: &ListedForm| form.barred().is_some() || matches!(form.mark, Some(FitMark::Unread { .. }));
        let weight = |form: &ListedForm| if waits(form) { u64::MAX } else { form.weight() };
        self.form(size).map_or(0, weight)
    }

    pub(crate) fn weighed(&self, size: u32) -> bool {
        matches!(self.seen(size), Some(FormWeight::Weighed(_)))
    }

    pub(crate) fn weigh(&mut self, size: u32, weight: FormWeight) {
        if let Some(form) = self.forms.iter_mut().find(|form| form.size == size) {
            form.seen = Some(weight);
            form.asked = AskedNext::Beside;
        }
    }

    pub(crate) fn refused(&self) -> u64 {
        let refused = self.forms.iter().filter(|form| matches!(form.seen, Some(FormWeight::Refused { .. })));
        refused.map(|form| form.told).max().unwrap_or(0)
    }

    pub(crate) fn exceed(&mut self, free: u64, beside: u64) {
        for form in &mut self.forms {
            let Some(FormWeight::Refused { again }) = form.seen else { continue };
            let had = free.saturating_sub(beside).saturating_add(u64::from(again));
            form.seen = Some(FormWeight::Beyond { free, had, offered: u64::MAX });
        }
    }

    pub(crate) fn offer(&mut self, room: DeviceRoom, lodged: Option<u32>) {
        let open = self.forms.iter_mut().filter(|form| lodged != Some(form.size));
        open.for_each(|form| *form = form.offered(room));
    }
}
