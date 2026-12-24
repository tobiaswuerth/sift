mod styles;
mod items;
mod merges;
mod story;
mod symbols;
mod body;
mod notes;
mod flow;

use crate::fault::ConvertFault;
use crate::input::Input;
use crate::office::budget::PartBudget;
use crate::office::illustrations::Illustrated;
use crate::office::package::OfficeFile;
use crate::office::xml::Namespace;
use crate::word::body::read_items;
use crate::word::flow::Flow;
use crate::word::notes::Notes;
use crate::word::story::{PagePlan, Rules, Story, planned};
use crate::word::styles::ParagraphStyles;

pub(crate) fn parse(input: Input<'_>) -> Result<Illustrated<'_>, ConvertFault> {
    let mut package = OfficeFile::open(input)?;
    let main = package.main()?;
    let relations = package.relations(&main)?;
    let styles = ParagraphStyles::read(&mut package, &relations)?;
    let budget = PartBudget::default();
    let aside = Rules { styles: &styles, relations: &relations, budget: &budget, story: Story::Aside };
    let notes = Notes::read(&mut package, aside)?;
    let PagePlan { paging, starts } = planned(&mut package, &main)?;
    let (rules, before) = (Rules { story: Story::Body(paging), ..aside }, budget.clone());
    let mut flow = Flow::new(&notes, starts);
    let mut events = package.part(&main)?;
    events.root()?;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "body") {
            read_items(&mut events, rules, &mut |item| {
                budget.back_to(&before);
                flow.place(&item)
            })?;
        } else {
            events.skip()?;
        }
    }
    drop(events);
    Ok(flow.finish(package.closed()))
}
