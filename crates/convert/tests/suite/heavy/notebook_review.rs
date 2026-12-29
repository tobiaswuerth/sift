use sift_core::text::Kind;
use sift_proto::readout::Readout;

use crate::html_text::block;
use crate::html_text::prose;
use crate::notebook_review::MOST_PIECES;
use crate::notebook_review::TOO_MANY;
use crate::notebook_review::empties;
use crate::notebook_review::notebook;
use crate::notebook_review::raw_cells;
use crate::notebook_review::through_the_worker;
use crate::office::Tested;

#[test]
fn millions_of_empty_outputs_cost_no_memory() -> Tested<()> {
    let json = format!(r#"{{"cells":[{{"cell_type":"code","source":"x = 1","outputs":[{}]}}]}}"#, empties("{}"));
    assert_eq!(through_the_worker(json)?, Readout::whole(vec![block(Kind::Code, "x = 1")]));
    Ok(())
}

#[test]
fn millions_of_empty_cells_and_sheets_cost_no_memory() -> Tested<()> {
    let last = r#"{"cell_type":"raw","source":"last"}"#;
    let cells = format!(r#"{{"cells":[{},{last}]}}"#, empties("{}"));
    assert_eq!(through_the_worker(cells)?, Readout::whole(vec![prose("last")]));
    let sheets = format!(r#"{{"worksheets":[{},{{"cells":[{last}]}}]}}"#, empties("{}"));
    assert_eq!(through_the_worker(sheets)?, Readout::whole(vec![prose("last")]));
    Ok(())
}

#[test]
fn a_notebook_is_read_up_to_its_most_blocks_and_refused_beyond_in_worksheets() -> Tested<()> {
    let most = notebook(&format!(r#"{{"cells":[{}]}}"#, raw_cells(MOST_PIECES)))?;
    assert_eq!(most.len(), MOST_PIECES);
    let over = raw_cells(MOST_PIECES.saturating_add(1));
    let refusal = notebook(&format!(r#"{{"worksheets":[{{"cells":[{over}]}}]}}"#)).err();
    assert_eq!(refusal.map(|refused| refused.to_string()), Some(TOO_MANY.to_owned()));
    Ok(())
}
