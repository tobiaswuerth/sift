use super::named::{ADDRESS_SET, APPOINTMENT_SET, NamedProperty, TASK_SET};
use crate::calendar::from_1601;
use crate::mail::letter::dated;

pub(super) const WHOLE_NUMBER: u16 = 0x0003;
pub(super) const YES_OR_NO: u16 = 0x000B;
pub(super) const TIME: u16 = 0x0040;
const UNSET_DAY: u64 = 91_515_139_200;
const LOW_BIT: u64 = 1;
const STATES: [&str; 5] = ["not started", "in progress", "complete", "waiting on someone else", "deferred"];

#[derive(Clone, Copy)]
pub(super) enum ItemSource {
    Own(u16),
    Named(NamedProperty),
    Mailbox { address: NamedProperty, shown: NamedProperty },
    Moment { time: NamedProperty, zone: NamedProperty },
    Stored { property: NamedProperty, form: StoredForm },
}

#[derive(Clone, Copy)]
pub(super) enum StoredForm {
    Day,
    State,
    Done,
}

impl StoredForm {
    pub(super) const fn kind(self) -> u16 {
        match self {
            Self::Day => TIME,
            Self::State => WHOLE_NUMBER,
            Self::Done => YES_OR_NO,
        }
    }

    pub(super) fn told(self, value: u64) -> Option<String> {
        match self {
            Self::Day => {
                let seconds = from_1601(value).filter(|seconds| *seconds < UNSET_DAY)?;
                dated(seconds)?.split_once('T').map(|(day, _)| day.to_owned())
            }
            Self::State => {
                let state = u32::try_from(value & u64::from(u32::MAX)).ok()?;
                STATES.get(usize::try_from(state).ok()?).map(|state| (*state).to_owned())
            }
            Self::Done => Some(if value & LOW_BIT == 0 { "no" } else { "yes" }.to_owned()),
        }
    }
}

pub(super) struct ItemDetail {
    pub(super) field: &'static str,
    pub(super) label: &'static str,
    pub(super) source: ItemSource,
}

#[derive(Default)]
pub(super) struct DetailText {
    pub(super) text: String,
    pub(super) in_utc: bool,
}

struct ItemForm {
    classes: &'static [&'static str],
    details: &'static [ItemDetail],
}

const CONTACT_NAME: u16 = 0x3001;
const CONTACT_COMPANY: u16 = 0x3A16;
const CONTACT_JOB: u16 = 0x3A17;
const WORK_PHONE: u16 = 0x3A08;
const SECOND_WORK_PHONE: u16 = 0x3A1B;
const COMPANY_PHONE: u16 = 0x3A57;
const MOBILE_PHONE: u16 = 0x3A1C;
const HOME_PHONE: u16 = 0x3A09;
const SECOND_HOME_PHONE: u16 = 0x3A2F;
const FIRST_PHONE: u16 = 0x3A1A;
const OTHER_PHONE: u16 = 0x3A1F;
const CALLBACK_PHONE: u16 = 0x3A02;
const RADIO_PHONE: u16 = 0x3A1D;
const CAR_PHONE: u16 = 0x3A1E;
const PAGER_PHONE: u16 = 0x3A21;
const ISDN_PHONE: u16 = 0x3A2D;
const ASSISTANT_PHONE: u16 = 0x3A2E;
const TEXT_PHONE: u16 = 0x3A4B;
const TASK_STATE: NamedProperty = NamedProperty { set: TASK_SET, number: 0x8101 };
const TASK_DUE: NamedProperty = NamedProperty { set: TASK_SET, number: 0x8105 };
const TASK_DONE: NamedProperty = NamedProperty { set: TASK_SET, number: 0x811C };
const APPOINTMENT_START: NamedProperty = NamedProperty { set: APPOINTMENT_SET, number: 0x820D };
const APPOINTMENT_START_ZONE: NamedProperty = NamedProperty { set: APPOINTMENT_SET, number: 0x825E };
const APPOINTMENT_END: NamedProperty = NamedProperty { set: APPOINTMENT_SET, number: 0x820E };
const APPOINTMENT_END_ZONE: NamedProperty = NamedProperty { set: APPOINTMENT_SET, number: 0x825F };
const APPOINTMENT_PLACE: NamedProperty = NamedProperty { set: APPOINTMENT_SET, number: 0x8208 };
const FIRST_MAILBOX: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x8083 };
const FIRST_MAILBOX_SHOWN: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x8084 };
const SECOND_MAILBOX: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x8093 };
const SECOND_MAILBOX_SHOWN: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x8094 };
const THIRD_MAILBOX: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x80A3 };
const THIRD_MAILBOX_SHOWN: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x80A4 };
const WORK_ADDRESS: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x801B };
const HOME_ADDRESS: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x801A };
const OTHER_ADDRESS: NamedProperty = NamedProperty { set: ADDRESS_SET, number: 0x801C };

const ITEM_FORMS: &[ItemForm] = &[
    ItemForm {
        classes: &["ipm.appointment", "ipm.schedule.meeting"],
        details: &[
            ItemDetail {
                field: "start",
                label: "Start",
                source: ItemSource::Moment { time: APPOINTMENT_START, zone: APPOINTMENT_START_ZONE },
            },
            ItemDetail {
                field: "end",
                label: "End",
                source: ItemSource::Moment { time: APPOINTMENT_END, zone: APPOINTMENT_END_ZONE },
            },
            ItemDetail { field: "place", label: "Place", source: ItemSource::Named(APPOINTMENT_PLACE) },
        ],
    },
    ItemForm {
        classes: &["ipm.task"],
        details: &[
            ItemDetail {
                field: "due",
                label: "Due",
                source: ItemSource::Stored { property: TASK_DUE, form: StoredForm::Day },
            },
            ItemDetail {
                field: "state",
                label: "State",
                source: ItemSource::Stored { property: TASK_STATE, form: StoredForm::State },
            },
            ItemDetail {
                field: "done",
                label: "Done",
                source: ItemSource::Stored { property: TASK_DONE, form: StoredForm::Done },
            },
        ],
    },
    ItemForm {
        classes: &["ipm.contact"],
        details: &[
            ItemDetail { field: "name", label: "Name", source: ItemSource::Own(CONTACT_NAME) },
            ItemDetail { field: "job", label: "Job", source: ItemSource::Own(CONTACT_JOB) },
            ItemDetail { field: "company", label: "Company", source: ItemSource::Own(CONTACT_COMPANY) },
            ItemDetail {
                field: "email",
                label: "Email",
                source: ItemSource::Mailbox { address: FIRST_MAILBOX, shown: FIRST_MAILBOX_SHOWN },
            },
            ItemDetail {
                field: "email",
                label: "Email",
                source: ItemSource::Mailbox { address: SECOND_MAILBOX, shown: SECOND_MAILBOX_SHOWN },
            },
            ItemDetail {
                field: "email",
                label: "Email",
                source: ItemSource::Mailbox { address: THIRD_MAILBOX, shown: THIRD_MAILBOX_SHOWN },
            },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(WORK_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(SECOND_WORK_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(COMPANY_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(MOBILE_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(HOME_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(SECOND_HOME_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(FIRST_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(OTHER_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(CALLBACK_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(RADIO_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(CAR_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(PAGER_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(ISDN_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(ASSISTANT_PHONE) },
            ItemDetail { field: "phone", label: "Phone", source: ItemSource::Own(TEXT_PHONE) },
            ItemDetail { field: "address", label: "Address", source: ItemSource::Named(WORK_ADDRESS) },
            ItemDetail { field: "address", label: "Address", source: ItemSource::Named(HOME_ADDRESS) },
            ItemDetail { field: "address", label: "Address", source: ItemSource::Named(OTHER_ADDRESS) },
        ],
    },
];

pub(super) fn details(class: &str) -> &'static [ItemDetail] {
    let class = class.to_ascii_lowercase();
    let within = |known: &&str| class.strip_prefix(*known).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
    let form = ITEM_FORMS.iter().find(|form| form.classes.iter().any(within));
    form.map_or(&[], |form| form.details)
}
