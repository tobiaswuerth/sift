use std::io::{self, Write};
use std::sync::Mutex;

use sift_core::held::locked;
use sift_proto::stream::send;
use sift_proto::worker::WorkerNews;

pub struct NewsOut {
    to: Mutex<Box<dyn Write + Send>>,
}

impl NewsOut {
    #[must_use]
    pub fn new(to: Box<dyn Write + Send>) -> Self {
        Self { to: Mutex::new(to) }
    }

    pub fn tell(&self, news: &WorkerNews) -> io::Result<()> {
        send(&mut *locked(&self.to), news)
    }
}
