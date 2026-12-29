mod html_drawn;
mod office;
mod excel;
mod excel_languages;
mod excel_merges;
mod excel_rows;
mod excel_formats;
mod excel_odd;
mod excel_shown;
mod excel_workbook;
mod excel_columns;
mod excel_hostile;
mod raised_figures;
mod terminal_text;
mod weaving;
mod running_titles;
mod word;
mod word_nested;
mod word_styles;
mod word_text;
mod word_boxes;
mod word_forms;
mod word_marks;
mod word_notes;
mod word_numbers;
mod word_pages;
mod word_tables;
mod powerpoint;
mod extensions;
mod html_text;
mod html_markup;
mod html_hidden;
mod html_tables;
mod office_hostile;
mod powerpoint_layouts;
mod powerpoint_numbers;
mod powerpoint_shapes;
mod office_xml;
mod office_archive;
mod office_package;
mod office_limits;
mod parse;
mod by_path;
mod worker;
mod by_path_worker;
mod managers;
mod zipped;
mod zipped_hostile;
mod zipped_limits;
mod chooser;
mod tarred_kit;
mod tarred;
mod tarred_hostile;
mod tarred_limits;
mod mail_build;
mod mail_eml;
mod mail_parts;
mod msg_build;
mod mail_msg;
mod mail_msg_parts;
mod mail_hostile;
mod mail_limits;
mod mail_msg_cut;
mod holders_hostile;
mod pdf_kit;
mod pdf_text;
mod pdf_outline;
mod pdf_hostile;
mod open_kit;
mod rtf_text;
mod rtf_letters;
mod rtf_tables;
mod rtf_web;
mod rtf_hostile;
mod rtf_review;
mod mail_msg_pages;
mod mail_msg_rich;
mod mail_msg_damaged;
mod mail_msg_codes;
mod mail_charsets;
mod zipped_names;
mod notebook;
mod notebook_hostile;
mod notebook_review;
mod saved_page;
mod new_kinds;
mod open_text;
mod open_tables;
mod open_sheet;
mod open_sheet_hidden;
mod open_sheet_merges;
mod open_deck;
mod open_hostile;
mod open_repeats;
mod worker_memory;
mod mail_msg_locale;
mod mail_msg_web;
mod open_extras;
mod open_review;
mod pdf_boxes;
mod open_numbers;
mod open_parts;
mod open_bounds;
mod holders_review;
mod mail_unread;
mod mail_msg_unread;
mod rtf_wrapped;
mod mail_notes;
mod mail_msg_forms;
mod letter_sets;
mod html_sets;
mod pdf_paragraphs;
mod pdf_pages;
mod pdf_reading;
mod pdf_pictured;
mod pdf_figures;
mod pdf_captions;
mod pdf_parts;
mod pdf_drawing;
mod pdf_drawing_limits;
mod pdf_ticked;
mod pdf_within;
mod open_furniture;
mod open_flat;
mod rtf_numbers;
mod rtf_pictures;
mod notebook_shown;
mod mail_items;
mod mail_details;

use std::error::Error;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_convert::{Allotment, Process};
use sift_core::hash::checksum;
use sift_core::time::Clock;
use sift_proto::converting::{Message, Sent};
use sift_proto::stream::{receive, send};
use sift_testkit::clock::Still;

pub(crate) type Tested = Result<(), Box<dyn Error + Send + Sync>>;

pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
pub(crate) const ALLOTTED: Allotment = Allotment { memory: 96 << 20, patience: PATIENCE };

pub(crate) fn clock() -> Arc<dyn Clock> {
    Arc::new(Still::default())
}

pub(crate) fn server(
    script: impl FnOnce(&mut dyn Read, &mut dyn Write) -> Tested + Send + 'static,
    patience: Duration,
) -> Result<(Process, JoinHandle<Tested>), Box<dyn Error + Send + Sync>> {
    served_at(script, patience, clock())
}

pub(crate) fn served_at(
    script: impl FnOnce(&mut dyn Read, &mut dyn Write) -> Tested + Send + 'static,
    patience: Duration,
    clock: Arc<dyn Clock>,
) -> Result<(Process, JoinHandle<Tested>), Box<dyn Error + Send + Sync>> {
    let (from_client_read, from_client_write) = io::pipe()?;
    let (to_client_read, to_client_write) = io::pipe()?;
    let running = std::thread::spawn(move || {
        let mut from = from_client_read;
        let mut to = to_client_write;
        script(&mut from, &mut to)
    });
    let worker = Process::paired(Box::new(from_client_write), Box::new(to_client_read), patience, clock)?;
    Ok((worker, running))
}

pub(crate) fn finished(server: JoinHandle<Tested>) -> Tested {
    server.join().map_err(|_panicked| "the fake converter panicked")?
}

pub(crate) fn framed(body: &[u8]) -> Vec<u8> {
    let length = u64::try_from(body.len()).unwrap_or(u64::MAX);
    let header = [length.to_le_bytes(), checksum(body).to_le_bytes()].concat();
    [header, body.to_vec()].concat()
}

pub(crate) const fn nothing() -> Sent {
    Sent::Bytes(Vec::new())
}

pub(crate) fn drain(from: &mut dyn Read) -> Tested {
    while receive::<Message>(from)?.is_some() {}
    Ok(())
}

pub(crate) fn answer(to: &mut dyn Write, message: &Message) -> Tested {
    Ok(send(to, message)?)
}
mod unstated_sets;
mod picture_samples;
mod picture_kit;
mod pictures;
mod pictures_drawn;
mod pictures_bitmap;
mod pictures_tiff;
mod pictures_weighed;
mod pictures_bounded;
mod pictures_passes;
mod office_pictures;
mod office_shown;
mod leaving_out;
mod stopping;
mod turns;
mod pictures_limits;
mod pictures_hostile;
mod pictures_breaking;
mod mail_shown;
mod mail_tasks;
mod heavy;
mod own_bytes;
mod checked_reading;
mod described_pictures;
mod page_windows;
mod controls;
mod by_path_changed;
mod html_loose;
mod html_named;
mod html_numbers;
mod html_open;
mod html_layout;
mod mail_forms;
mod pausing;
mod sheet_labels;
mod office_lost;
mod pdf_filled;
mod pictures_shades;
