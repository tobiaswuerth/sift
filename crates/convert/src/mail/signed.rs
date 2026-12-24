use crate::blocks::noted;
use crate::mail::eml;
use crate::mail::letter::Letter;

const SIGNED_CLASS: &str = ".multipartsigned";

pub(super) fn is_signed(class: &str) -> bool {
    class.to_ascii_lowercase().ends_with(SIGNED_CLASS)
}

pub(super) fn opened(letter: Letter, sealed: &[u8], wanted: fn(&str) -> bool) -> Letter {
    match eml::parse(sealed, wanted) {
        Ok(Letter { body, enclosed, .. }) if !(body.is_empty() && enclosed.is_empty()) => {
            Letter { body: letter.body.into_iter().chain(body).collect(), enclosed, ..letter }
        }
        Ok(_) => letter,
        Err(fault) => {
            let told =
                format!("The signed text cannot be read ({fault}): open the message in a mail program to read it");
            Letter { body: letter.body.into_iter().chain([noted(&told)]).collect(), ..letter }
        }
    }
}
