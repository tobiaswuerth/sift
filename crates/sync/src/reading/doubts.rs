use std::fmt::Display;

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_core::wire::Damaged;
use sift_encode::{LinkLost, WorkerFault};
use sift_proto::page::{PIXEL_BYTES, Picture};

use super::halt::ReadingHalt;
use super::picture_at_model::{LookedAtAs, PictureAtModel};
use super::witness::{Witness, WordsSeen, WrittenPage};
use crate::losses::MOST_RUNS;
use crate::report::{AgentLosses, LostWork};

const CONTROL_SIDE: u32 = 64;
const CONTROL_SHADE: u8 = u8::MAX;
const ENDED_BY_A_PAGE: &str = "ended the reading model";
const ENDED_BY_ANY: &str = "the reading model ends on a blank page too, so no page is blamed";
const UNPROVEN: &str = "the reading model ended on every page it had to write for, so no page is blamed and all wait";
const UNREAD_SINCE: &str = "no page was read since, so none is blamed and all wait";
const WITHOUT_WORDS: &str = "the reading model no longer writes the text of a page it had read, so no page is blamed";
const WORDLESS: &str = "it answers without a letter";
const MOST_UNPROVEN: usize = 8;

struct LostPicture {
    hash: ContentHash,
    fault: WorkerFault,
}

pub(super) struct BlamedPicture {
    pub(super) hash: ContentHash,
    pub(super) reason: String,
}

#[derive(Default)]
pub(super) struct Doubts {
    pub(super) witness: Witness,
    beside_control: Option<LostPicture>,
    unproven: Vec<LostPicture>,
}

pub(super) type NextProof = Result<Option<PictureAtModel>, ReadingHalt>;

impl Doubts {
    pub(super) fn doubt(&mut self, hash: ContentHash, fault: WorkerFault) -> NextProof {
        let control = control().map_err(|Damaged| unblamed(&fault))?;
        self.beside_control = Some(LostPicture { hash, fault });
        Ok(Some(PictureAtModel::proof(LookedAtAs::Control, control)))
    }

    pub(super) fn proof_read(&mut self, proof: &PictureAtModel) -> NextProof {
        if proof.looked_at_as == LookedAtAs::Control {
            return self.control_passed();
        }
        if let Some(reason) = proof.refused() {
            return Err(wordless(reason));
        }
        self.witness.hear(&proof.hash, proof.written);
        if proof.written == WordsSeen::Words { Ok(None) } else { Err(wordless(&WORDLESS)) }
    }

    pub(super) fn control_lost(&mut self, fault: &WorkerFault) -> NextProof {
        if matches!(fault, WorkerFault::Lost(_)) {
            return self.control_passed();
        }
        Err(unblamed(self.beside_control.as_ref().map_or(fault, |doubted| &doubted.fault)))
    }

    pub(super) fn proven(&mut self) -> Vec<BlamedPicture> {
        if !self.witness.wrote_since_a_page_began_to_fail() {
            return Vec::new();
        }
        let blamed = |LostPicture { hash, fault }| BlamedPicture { hash, reason: given_up(&fault) };
        std::mem::take(&mut self.unproven).into_iter().map(blamed).collect()
    }

    pub(super) fn leave_out(&mut self, unwanted: impl Fn(&ContentHash) -> bool) {
        self.unproven.retain(|lost| !unwanted(&lost.hash));
    }

    pub(super) fn unproven(&self) -> Option<String> {
        self.unproven.first().map(|lost| unproven(&lost.fault))
    }

    fn control_passed(&mut self) -> NextProof {
        self.unproven.extend(self.beside_control.take());
        if self.witness.wrote_since_a_page_began_to_fail() {
            return Ok(None);
        }
        if let Some(page) = self.witness.page() {
            return Ok(Some(PictureAtModel::proof(LookedAtAs::Witness, page.clone())));
        }
        let full = self.unproven().filter(|_| self.unproven.len() >= MOST_UNPROVEN);
        full.map_or(Ok(None), |why| Err(ReadingHalt::Said(why)))
    }
}

fn control() -> Result<WrittenPage, Damaged> {
    let blank = [CONTROL_SHADE].repeat(at(CONTROL_SIDE.saturating_mul(CONTROL_SIDE).saturating_mul(PIXEL_BYTES)));
    Ok(WrittenPage { picture: Picture::new(CONTROL_SIDE, CONTROL_SIDE, blank)?, hash: ContentHash::default() })
}

fn unblamed(fault: &WorkerFault) -> ReadingHalt {
    ReadingHalt::Said(format!("{ENDED_BY_ANY}: {fault}"))
}

fn wordless(why: &dyn Display) -> ReadingHalt {
    ReadingHalt::Said(format!("{WITHOUT_WORDS}: {why}"))
}

pub(super) fn weigh_loss(left: u32, fault: &WorkerFault) -> Result<(), ReadingHalt> {
    let lost = matches!(fault, WorkerFault::Lost(_));
    if lost && left > 0 {
        return Ok(());
    }
    Err(ReadingHalt::Said(if lost { unproven(fault) } else { fault.to_string() }))
}

fn unproven(fault: &WorkerFault) -> String {
    if matches!(fault, WorkerFault::Lost(_)) {
        return format!("{}: {UNREAD_SINCE}", given_up(fault));
    }
    format!("{UNPROVEN}: {fault}")
}

fn given_up(fault: &WorkerFault) -> String {
    if let WorkerFault::Lost(LinkLost { agent, .. }) = fault {
        return AgentLosses { agent: agent.clone(), times: MOST_RUNS }.over(LostWork::Page);
    }
    format!("{ENDED_BY_A_PAGE} {MOST_RUNS} times: {fault}")
}
