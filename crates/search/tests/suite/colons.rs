use sift_search::refusal::Refusal;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_document_whose_name_holds_a_colon_is_read_by_its_name_alone() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a:b.md", "zebra\nstripes");
    kit.sync()?;
    let named = kit.read("kit/a:b.md", 100)?;
    assert_eq!((named.at.as_str(), named.text.as_str()), ("kit/a:b.md:1-2", "zebra\nstripes"));
    assert_eq!(kit.read("kit/a:b.md:2-2", 100)?.text, "stripes");
    let malformed = kit.read("kit/a:b.md:two", 100).err();
    assert_eq!(malformed, Some(Refusal::Pointer("kit/a:b.md:two".to_owned())));
    Ok(())
}
