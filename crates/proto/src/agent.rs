use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer, flag};

use crate::block::read_listed;
use crate::calls::{ModelAnswer, read_answer, write_answer};
use crate::readout::{brief, hash, short};
use crate::wired::TalkMessage;
use crate::worker::{CallAt, MOST_SIGNED, ModelFacts, read_call_at, read_facts, write_calls_at, write_facts};

pub const MOST_DEVICES_TOLD: u64 = 64;
pub const MOST_HOSTINGS_TOLD: u64 = 1 << 10;

const TOLD_JOINED: u8 = 21;
const TOLD_FACTS: u8 = 22;
const TOLD_ANSWER: u8 = 23;
const TOLD_REFUSED: u8 = 24;
const TOLD_FAILED: u8 = 25;
const TOLD_SIGN: u8 = 26;
const TOLD_STATE: u8 = 27;
const TOLD_CROWDED: u8 = 28;
const TOLD_UNABLE: u8 = 29;
const TOLD_HELD: u8 = 30;
const TOLD_NOT_NOW: u8 = 31;

const STANDINGS: [HostingStands; 6] = [
    HostingStands::Out,
    HostingStands::Loading,
    HostingStands::In,
    HostingStands::Leaving,
    HostingStands::Fetching,
    HostingStands::Awaited,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceFacts {
    pub card: Option<u32>,
    pub name: String,
    pub total: u64,
    pub free: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelLoading {
    pub model: u32,
    pub step: u32,
    pub steps: u32,
    pub spent_ms: u64,
    pub usual_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentSign {
    pub calls: Vec<CallAt>,
    pub loading: Vec<ModelLoading>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostingStands {
    Out,
    Loading,
    In,
    Leaving,
    Fetching,
    Awaited,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostingTold {
    pub package: ContentHash,
    pub card: Option<u32>,
    pub stands: HostingStands,
    pub size: u32,
    pub bytes: u64,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MachineState {
    pub devices: Vec<DeviceFacts>,
    pub hostings: Vec<HostingTold>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentTold {
    Joined { version: u32, devices: Vec<DeviceFacts> },
    Facts { model: u32, facts: ModelFacts, size: u64, ahead: u32 },
    Answer(ModelAnswer),
    Refused { call: u64, reason: String },
    Failed { call: u64, model: u32, reason: String },
    Sign(AgentSign),
    State(MachineState),
    Crowded { call: u64 },
    NotNow { call: u64, reason: String },
    Unable { call: u64, model: u32, reason: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentHeld {
    pub state: MachineState,
    pub engines: u64,
    pub calls: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CloseAnswer {
    Held(AgentHeld),
    Told(AgentTold),
}

fn write_card(writer: &mut Writer, card: Option<u32>) {
    writer.byte(u8::from(card.is_some()));
    writer.number(u64::from(card.unwrap_or_default()));
}

fn write_free(writer: &mut Writer, free: Option<u64>) {
    writer.byte(u8::from(free.is_some()));
    if let Some(bytes) = free {
        writer.number(bytes);
    }
}

fn read_free(reader: &mut Reader<'_>) -> Result<Option<u64>, Damaged> {
    if flag(reader)? { Ok(Some(reader.number()?)) } else { Ok(None) }
}

fn read_card(reader: &mut Reader<'_>) -> Result<Option<u32>, Damaged> {
    let (carded, card) = (flag(reader)?, reader.small()?);
    Ok(carded.then_some(card))
}

fn write_devices(writer: &mut Writer, devices: &[DeviceFacts]) {
    writer.number(wide(devices.len()));
    for device in devices {
        write_card(writer, device.card);
        writer.text(brief(&device.name));
        writer.number(device.total);
        write_free(writer, device.free);
    }
}

fn read_device(reader: &mut Reader<'_>) -> Result<DeviceFacts, Damaged> {
    Ok(DeviceFacts {
        card: read_card(reader)?,
        name: short(reader)?,
        total: reader.number()?,
        free: read_free(reader)?,
    })
}

fn write_hostings(writer: &mut Writer, hostings: &[HostingTold]) {
    writer.number(wide(hostings.len()));
    for hosting in hostings {
        writer.raw(hosting.package.bytes());
        write_card(writer, hosting.card);
        let stands = STANDINGS.iter().position(|stands| *stands == hosting.stands);
        writer.byte(stands.and_then(|place| u8::try_from(place).ok()).unwrap_or(u8::MAX));
        writer.number(u64::from(hosting.size));
        writer.number(hosting.bytes);
        writer.text(brief(&hosting.why));
    }
}

fn read_hosting(reader: &mut Reader<'_>) -> Result<HostingTold, Damaged> {
    let (package, card) = (hash(reader)?, read_card(reader)?);
    let stands = STANDINGS.get(usize::from(reader.byte()?)).copied().ok_or(Damaged)?;
    Ok(HostingTold { package, card, stands, size: reader.small()?, bytes: reader.number()?, why: short(reader)? })
}

fn write_agent_sign(writer: &mut Writer, sign: &AgentSign) {
    write_calls_at(writer, &sign.calls);
    writer.number(wide(sign.loading.len()));
    for load in &sign.loading {
        for number in [load.model, load.step, load.steps] {
            writer.number(u64::from(number));
        }
        writer.number(load.spent_ms);
        writer.number(load.usual_ms);
    }
}

fn read_agent_sign(reader: &mut Reader<'_>) -> Result<AgentSign, Damaged> {
    let calls = read_listed(reader, MOST_SIGNED, read_call_at)?;
    let load = |held: &mut Reader<'_>| {
        let (model, step, steps) = (held.small()?, held.small()?, held.small()?);
        Ok(ModelLoading { model, step, steps, spent_ms: held.number()?, usual_ms: held.number()? })
    };
    Ok(AgentSign { calls, loading: read_listed(reader, MOST_SIGNED, load)? })
}

fn write_state(writer: &mut Writer, state: &MachineState) {
    write_devices(writer, &state.devices);
    write_hostings(writer, &state.hostings);
}

fn read_state(reader: &mut Reader<'_>) -> Result<MachineState, Damaged> {
    let devices = read_listed(reader, MOST_DEVICES_TOLD, read_device)?;
    Ok(MachineState { devices, hostings: read_listed(reader, MOST_HOSTINGS_TOLD, read_hosting)? })
}

fn write_reason(writer: &mut Writer, tag: u8, call: u64, reason: &str) {
    writer.byte(tag);
    writer.number(call);
    writer.text(brief(reason));
}

fn write_saying(writer: &mut Writer, told: &AgentTold) {
    match told {
        AgentTold::Joined { version, devices } => {
            writer.byte(TOLD_JOINED);
            writer.number(u64::from(*version));
            write_devices(writer, devices);
        }
        AgentTold::Facts { model, facts, size, ahead } => {
            writer.byte(TOLD_FACTS);
            writer.number(u64::from(*model));
            write_facts(writer, facts);
            writer.number(*size);
            writer.number(u64::from(*ahead));
        }
        AgentTold::Answer(answer) => {
            writer.byte(TOLD_ANSWER);
            write_answer(writer, answer);
        }
        AgentTold::Refused { call, reason } => write_reason(writer, TOLD_REFUSED, *call, reason),
        AgentTold::Crowded { call } => {
            writer.byte(TOLD_CROWDED);
            writer.number(*call);
        }
        AgentTold::NotNow { call, reason } => write_reason(writer, TOLD_NOT_NOW, *call, reason),
        AgentTold::Unable { call, model, reason } => {
            writer.byte(TOLD_UNABLE);
            writer.number(*call);
            writer.number(u64::from(*model));
            writer.text(brief(reason));
        }
        AgentTold::Failed { call, model, reason } => {
            writer.byte(TOLD_FAILED);
            writer.number(*call);
            writer.number(u64::from(*model));
            writer.text(brief(reason));
        }
        AgentTold::Sign(sign) => {
            writer.byte(TOLD_SIGN);
            write_agent_sign(writer, sign);
        }
        AgentTold::State(state) => {
            writer.byte(TOLD_STATE);
            write_state(writer, state);
        }
    }
}

fn read_unanswered(tag: u8, reader: &mut Reader<'_>) -> Result<AgentTold, Damaged> {
    Ok(match tag {
        TOLD_REFUSED => AgentTold::Refused { call: reader.number()?, reason: short(reader)? },
        TOLD_CROWDED => AgentTold::Crowded { call: reader.number()? },
        TOLD_NOT_NOW => AgentTold::NotNow { call: reader.number()?, reason: short(reader)? },
        TOLD_UNABLE => AgentTold::Unable { call: reader.number()?, model: reader.small()?, reason: short(reader)? },
        TOLD_FAILED => AgentTold::Failed { call: reader.number()?, model: reader.small()?, reason: short(reader)? },
        _ => return Err(Damaged),
    })
}

fn read_told(tag: u8, reader: &mut Reader<'_>) -> Result<AgentTold, Damaged> {
    Ok(match tag {
        TOLD_JOINED => AgentTold::Joined {
            version: reader.small()?,
            devices: read_listed(reader, MOST_DEVICES_TOLD, read_device)?,
        },
        TOLD_FACTS => AgentTold::Facts {
            model: reader.small()?,
            facts: read_facts(reader)?,
            size: reader.number()?,
            ahead: reader.small()?,
        },
        TOLD_ANSWER => AgentTold::Answer(read_answer(reader)?),
        TOLD_SIGN => AgentTold::Sign(read_agent_sign(reader)?),
        TOLD_STATE => AgentTold::State(read_state(reader)?),
        _ => return read_unanswered(tag, reader),
    })
}

impl TalkMessage for AgentTold {
    fn write(&self, writer: &mut Writer) {
        write_saying(writer, self);
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        read_told(reader.byte()?, reader)
    }
}

impl TalkMessage for CloseAnswer {
    fn write(&self, writer: &mut Writer) {
        match self {
            Self::Held(held) => {
                writer.byte(TOLD_HELD);
                write_state(writer, &held.state);
                writer.number(held.engines);
                writer.number(held.calls);
            }
            Self::Told(told) => write_saying(writer, told),
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        match reader.byte()? {
            TOLD_HELD => {
                let state = read_state(reader)?;
                Ok(Self::Held(AgentHeld { state, engines: reader.number()?, calls: reader.number()? }))
            }
            tag => read_told(tag, reader).map(Self::Told),
        }
    }
}
