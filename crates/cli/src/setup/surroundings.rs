use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;

use crate::named::Offering;
use crate::setup::answers::Answers;
use crate::setup::console::Console;
use crate::setup::directions::Scout;
use crate::setup::dwelling::Housing;

pub type Asking<'a> = &'a mut dyn FnMut(&Call) -> Result<Reply, Fault>;

pub struct Surroundings<'a> {
    pub home: &'a Home,
    pub answers: &'a Answers,
    pub housing: Housing<'a>,
    pub offering: Offering<'a>,
    pub scout: &'a Scout<'a>,
    pub console: Console<'a>,
    pub asking: Asking<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gait {
    Checking,
    Changing,
}

impl Gait {
    pub(crate) const fn checking(self) -> bool {
        matches!(self, Self::Checking)
    }
}
