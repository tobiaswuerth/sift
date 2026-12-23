use std::sync::Arc;
use std::time::Duration;

use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::stream::{Allowance, Pouring, Sink, write};
use sift_index::vectors::{Clustering, bits, head};
use sift_search::answer::Answer;
use sift_store::container::{Imprint, Packer};
use sift_store::failure::Failure;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};
use sift_testkit::seeded::Seeded;

use crate::clustering::{Plain, merge_but, refiled};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const SIZE: usize = 100_000;
const GARAGE: &str = "the car stands in the garage";
const UNMEANT: &str = "kit/garage.md:1-1";
const MEANT: &str = "kit/lot.md:1-1";

pub(crate) fn row_of(kit: &Kit, path: &str) -> Result<usize, Box<dyn std::error::Error>> {
    let (io, snapshot) = (kit.collection.bulk(), kit.collection.snapshot());
    let [part] = snapshot.parts() else { return Err("one segment alone".into()) };
    let entry = snapshot.catalog().get(io, path)?.ok_or("its entry")?;
    let content = part.opened.texts.hashes().find(io, entry.state.content().ok_or("its content")?.bytes())?;
    let mut rows = 0..part.opened.rows.count();
    let own = rows.find(|row| part.opened.rows.span(io, *row).ok().flatten().map(|span| span.content) == content);
    Ok(at(own.ok_or("its row")?))
}

fn plain(filed: &Plain<'_>, codes: &[u8]) -> Result<Imprint, Failure> {
    let signed = |code: &[u8]| bits(&code.iter().map(|value| f32::from(value.cast_signed())).collect::<Vec<f32>>());
    let signs: Vec<u8> = codes.chunks(at(filed.span.width)).flat_map(signed).collect();
    let mut packer = Packer::begin(filed.collection.files().draft(&filed.name)?, "head")?;
    packer.write(&head(filed.span, Clustering::default()))?;
    for (tag, bytes) in [("bits", signs.as_slice()), ("codes", codes)] {
        packer.section(tag)?;
        packer.write(bytes)?;
    }
    packer.finish()
}

fn by_cluster(filed: &Plain<'_>, codes: &[u8]) -> Result<Imprint, Failure> {
    let Plain { collection, name, span, .. } = filed;
    let pour = |mut sink: &mut Sink<'_>| codes.chunks_exact(at(span.width)).try_for_each(&mut sink);
    let allowance = Allowance::default();
    write(&Pouring { collection, io: collection.bulk(), name, span: *span, allowance }, &pour).map(|made| made.imprint)
}

fn blanked(kit: &Kit, write: fn(&Plain<'_>, &[u8]) -> Result<Imprint, Failure>) -> Tested {
    let row = row_of(kit, "garage.md")?;
    refiled(kit, |filed| {
        let mut codes = filed.codes.clone();
        codes.chunks_mut(at(filed.span.width)).skip(row).take(1).for_each(|code| code.fill(0));
        write(filed, &codes)
    })
}

fn places(answer: &Answer) -> Vec<&str> {
    answer.hits.iter().map(|hit| hit.at.as_str()).collect()
}

fn vector_files(kit: &Kit) -> Vec<u64> {
    let snapshot = kit.collection.snapshot();
    snapshot.parts().iter().flat_map(|part| part.vectors.iter().map(|file| file.id())).collect()
}

#[test]
fn a_passage_whose_vector_is_a_row_of_zeros_is_found_by_its_words_and_never_by_meaning() -> Tested {
    for write in [plain, by_cluster] {
        let kit = Kit::new()?;
        let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["automobile", "car"]])));
        let mut seeded = Seeded::new(48);
        for number in 0..12 {
            kit.tree.put(&format!("filler/f{number}.txt"), &format!("n{number} {}", seeded.words(8)));
        }
        kit.tree.put("garage.md", GARAGE);
        kit.tree.put("lot.md", "car car");
        kit.sync()?;
        merge_but(&kit, &[])?;
        encode(&kit, &encoder, EVERY)?;
        assert!(places(&meant(&kit, "automobile", SIZE, Some(&encoder))?).contains(&UNMEANT));
        blanked(&kit, write)?;
        let files = vector_files(&kit);
        encode(&kit, &encoder, EVERY)?;
        assert_eq!(vector_files(&kit), files, "a row of zeros is done and is not encoded again");
        let by_meaning = meant(&kit, "automobile", SIZE, Some(&encoder))?;
        assert_eq!(places(&by_meaning).first().copied(), Some(MEANT));
        assert!(!places(&by_meaning).contains(&UNMEANT));
        let by_words = meant(&kit, "garage", SIZE, Some(&encoder))?;
        assert_eq!(places(&by_words).iter().filter(|at| **at == UNMEANT).count(), 1);
        assert_eq!([by_meaning.partial, by_words.partial], [None, None]);
    }
    Ok(())
}
