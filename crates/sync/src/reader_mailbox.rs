use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

use crate::drawing_news::DrawnNews;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MailComing {
    #[default]
    FilesAndPages,
    PagesAlone,
    Nothing,
}

#[derive(Default)]
struct Mail {
    news: VecDeque<DrawnNews>,
    rung: bool,
    comes: MailComing,
}

#[derive(Default)]
pub(crate) struct ReaderMailbox {
    mail: Mutex<Mail>,
    came: Condvar,
}

impl ReaderMailbox {
    fn put(&self, put: impl FnOnce(&mut Mail)) {
        put(&mut locked(&self.mail));
        self.came.notify_all();
    }

    pub(crate) fn ring(&self) {
        self.put(|mail| mail.rung = true);
    }

    pub(crate) fn tell(&self, news: DrawnNews) {
        self.put(|mail| mail.news.push_back(news));
    }

    pub(crate) fn meet_all_files(&self) {
        self.put(|mail| (mail.comes, mail.rung) = (MailComing::PagesAlone, true));
    }

    pub(crate) fn close(&self) {
        self.put(|mail| mail.comes = MailComing::Nothing);
    }

    pub(crate) fn news(&self, most: Duration) -> VecDeque<DrawnNews> {
        let quiet = |mail: &mut Mail| mail.news.is_empty() && !mail.rung && mail.comes != MailComing::Nothing;
        let mut mail = awaited(&self.came, locked(&self.mail), most, quiet);
        mail.rung = false;
        std::mem::take(&mut mail.news)
    }

    pub(crate) fn empty(&self) -> bool {
        locked(&self.mail).news.is_empty()
    }

    pub(crate) fn files_met(&self) -> bool {
        locked(&self.mail).comes != MailComing::FilesAndPages
    }

    pub(crate) fn closed(&self) -> bool {
        locked(&self.mail).comes == MailComing::Nothing
    }
}
