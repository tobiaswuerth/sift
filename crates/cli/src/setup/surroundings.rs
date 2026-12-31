use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;

use crate::engines::EngineMaker;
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
    pub maker: &'a dyn EngineMaker,
    pub console: Console<'a>,
    pub asking: Asking<'a>,
}
