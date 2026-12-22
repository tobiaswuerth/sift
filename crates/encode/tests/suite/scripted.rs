use sift_proto::message::{Message, Ticket};

use crate::{Talk, marked};

pub(crate) struct Shot {
    pub(crate) call: Ticket,
    pub(crate) rows: Vec<Vec<u32>>,
}

pub(crate) fn shot(talk: &mut Talk) -> Result<Shot, String> {
    let Some(Message::Encode { call, rows }) = talk.hear()? else {
        return Err("an encode".to_owned());
    };
    Ok(Shot { call, rows })
}

pub(crate) fn answer(talk: &mut Talk, shot: &Shot) -> Result<(), String> {
    let values = marked(shot.call.id, &shot.rows)?;
    talk.say(&Message::Vectors { id: shot.call.id, width: 3, values })
}
