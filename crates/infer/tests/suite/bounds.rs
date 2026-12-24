use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_proto::message::{Message, Model, Ticket};
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::model;
use crate::serve::{Counted, answered, call, described, encoded, hello, refusal};

const HEAD: usize = 16;

fn heaviest(rows: usize, tokens: usize) -> Message {
    let ticket = Ticket { id: u64::MAX, urgent: true, budget_ms: u32::MAX };
    Message::Encode { call: ticket, rows: vec![vec![u32::MAX; tokens]; rows] }
}

#[test]
fn a_call_as_large_as_the_model_allows_is_heard_and_one_byte_more_is_not_read() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let described = described(&package);
    assert_eq!((described.most_rows, described.most_tokens), (64, 64));
    let greeting = encoded(&[hello()])?.len();
    let whole = encoded(&[hello(), heaviest(64, 64)])?;
    let heard = answered(&loaded, &described, io::Cursor::new(whole.clone()))?;
    let (id, reason) = refusal(heard.answers.get(1)).ok_or("a refusal")?;
    assert_eq!((id, reason.contains("the token 4294967295")), (u64::MAX, true), "{reason}");
    heard.ended?;
    let body = whole.len().checked_sub(greeting + HEAD).ok_or("a body")?;
    let mut beyond = encoded(&[hello()])?;
    beyond.extend(u64::try_from(body + 1)?.to_le_bytes());
    beyond.extend(vec![0; 8 + body + 1]);
    let taken = Arc::new(AtomicUsize::new(0));
    let counted = Counted { from: io::Cursor::new(beyond), taken: Arc::clone(&taken) };
    let refused = answered(&loaded, &described, counted)?;
    let said = refused.ended.err().ok_or("the frame was read")?.to_string();
    assert_eq!(said, "a message larger than 20 KiB was announced");
    assert_eq!(taken.load(Ordering::SeqCst), greeting + HEAD);
    Ok(())
}

#[test]
fn a_row_longer_than_the_model_reads_is_refused_when_it_is_heard() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let long = Message::Encode { call: call(6), rows: vec![vec![1; 32], vec![1; 33]] };
    let described = Model { most_tokens: 32, ..described(&package) };
    let heard = answered(&loaded, &described, io::Cursor::new(encoded(&[hello(), long])?))?;
    let said = "a row holds 33 tokens, more than the recipe's 32: cut it to most_tokens";
    assert_eq!(refusal(heard.answers.get(1)), Some((6, said)));
    Ok(())
}

#[test]
fn a_row_longer_than_the_engines_take_is_refused_by_the_model_though_its_recipe_allows_more() -> Tested {
    let folder = tempfile::tempdir()?;
    sift_testkit::tiny::write(folder.path(), TinyModel::Qwen3)?;
    crate::recorded::placed(folder.path(), 8192)?;
    let (package, loaded) = crate::rig::load(folder.path())?;
    let lying = Model { most_tokens: 8192, ..described(&package) };
    let long = Message::Encode { call: call(2), rows: vec![vec![1; 4097]] };
    let heard = answered(&loaded, &lying, io::Cursor::new(encoded(&[hello(), long])?))?;
    let model_says = "a row holds 4097 tokens, more than the recipe's 4096: cut it to most_tokens";
    assert_eq!((package.formula().most_tokens, refusal(heard.answers.get(1))), (8192, Some((2, model_says))));
    Ok(())
}

#[test]
fn a_call_of_as_many_and_as_long_rows_as_the_model_states_is_handed_to_the_model() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let described = Model { most_tokens: 8192, ..described(&package) };
    let largest = Message::Encode { call: call(2), rows: vec![vec![1; 8192]; 64] };
    let heard = answered(&loaded, &described, io::Cursor::new(encoded(&[hello(), largest])?))?;
    let model_says = "a row holds 8192 tokens, more than the recipe's 64: cut it to most_tokens";
    assert_eq!(refusal(heard.answers.get(1)), Some((2, model_says)));
    Ok(())
}

#[test]
fn the_worker_of_a_model_for_long_rows_says_and_keeps_the_4096_tokens_its_engines_take() -> Tested {
    let recorded = crate::recorded::made_in(TinyModel::Qwen3, 8192)?;
    let folder = recorded.output.path().join(recorded.package.name().to_string());
    let long = Message::Encode { call: call(3), rows: vec![crate::rig::row(&mut Seeded::new(5), 4095)?] };
    let ran = crate::binary::run(&folder, &[], &[crate::binary::hello(""), long, Message::Bye])?;
    let Some(Message::Ready(ready)) = ran.messages.first() else { return Err("ready".into()) };
    assert_eq!((recorded.package.formula().most_tokens, ready.most_tokens), (8192, 4096));
    let said = "a row holds 4097 tokens, more than the recipe's 4096: cut it to most_tokens".to_owned();
    assert_eq!(ran.messages.get(1), Some(&Message::Refused { id: 3, reason: said }));
    Ok(())
}
