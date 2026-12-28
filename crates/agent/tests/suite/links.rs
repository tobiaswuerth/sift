use std::io::{self, Read};

use sift_agent::greeting::LinkAtGreeting;

use crate::piped::Settled;

pub(crate) struct FakeLink {
    pub(crate) from: Box<dyn Read + Send>,
    pub(crate) settled: Settled,
}

impl LinkAtGreeting for FakeLink {
    fn greeting(&mut self) -> &mut dyn Read {
        self.from.as_mut()
    }

    fn greeted(self: Box<Self>) -> io::Result<Box<dyn Read + Send>> {
        match self.settled {
            Settled::Ready => Ok(self.from),
            Settled::Broken => Err(io::Error::other("no such option")),
        }
    }
}

pub(crate) fn ready(from: impl Read + Send + 'static) -> Box<dyn LinkAtGreeting> {
    Box::new(FakeLink { from: Box::new(from), settled: Settled::Ready })
}
