use sift_plan::hosting::ModelGroup;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_start::FloatsTaken;

const OF_WHOLE_FLOATS: u32 = 1 << 16;

#[must_use]
pub const fn floats_of(kind: ModelKind, form: &ModelForm) -> FloatsTaken {
    let paged = matches!(kind, ModelKind::Layout | ModelKind::Lines | ModelKind::Reading | ModelKind::Describing);
    if paged && matches!(form, ModelForm::Prepared { .. }) { FloatsTaken::Whole } else { FloatsTaken::Inherited }
}

const fn set_of(kind: ModelKind) -> u32 {
    match kind {
        ModelKind::Embedding | ModelKind::Ranking => 0,
        ModelKind::Layout | ModelKind::Lines => 1,
        ModelKind::Reading => 2,
        ModelKind::Describing => 3,
    }
}

pub(crate) const fn group_with(kind: ModelKind, floats: FloatsTaken) -> ModelGroup {
    ModelGroup(match floats {
        FloatsTaken::Inherited => set_of(kind),
        FloatsTaken::Whole => set_of(kind).saturating_add(OF_WHOLE_FLOATS),
    })
}

#[must_use]
pub const fn group_of(kind: ModelKind, form: &ModelForm) -> ModelGroup {
    group_with(kind, floats_of(kind, form))
}

#[must_use]
pub const fn floats_in(group: ModelGroup) -> FloatsTaken {
    if group.0 < OF_WHOLE_FLOATS { FloatsTaken::Inherited } else { FloatsTaken::Whole }
}
