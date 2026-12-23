mod items;
mod merges;
mod styles;
mod story;
mod body;
mod notes;
mod flow;

use crate::fault::ConvertFault;
use crate::input::Input;
use crate::office::illustrations::Illustrated;
use crate::office::package::OfficeFile;
use crate::office::xml::Namespace;
use crate::word::body::read_items;
use crate::word::flow::Flow;
use crate::word::notes::Notes;
use crate::word::story::{Rules, Story, paging};
use crate::word::styles::ParagraphStyles;

pub(crate) fn parse(input: Input<'_>) -> Result<Illustrated<'_>, ConvertFault> {
    let mut package = OfficeFile::open(input)?;
    let main = package.main()?;
    let relations = package.relations(&main)?;
    let styles = ParagraphStyles::read(&mut package, &relations)?;
    let notes = Notes::read(&mut package, &relations, &styles)?;
    let rules = Rules { styles: &styles, relations: &relations, story: Story::Body(paging(&mut package, &main)?) };
    let mut flow = Flow::new(&notes);
    let mut events = package.part(&main)?;
    events.root()?;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "body") {
            read_items(&mut events, rules, &mut |item| flow.place(&item))?;
        } else {
            events.skip()?;
        }
    }
    drop(events);
    Ok(flow.finish(package.closed()))
}
