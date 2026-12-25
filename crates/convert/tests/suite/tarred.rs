use sift_core::text::Kind;

use crate::mail_build::{read_mail, under};
use crate::office::{Tested, paragraph, placed, word};
use crate::tarred_kit::{
    binary, file, gzip, header, long_name, member, pax, plain, read_as, record, refusal_of, resized, tar,
};
use crate::zipped::{TOO_DEEP, archive, blocks, listing, raw, refused, sourced};

fn read_tar(members: &[Vec<u8>]) -> Tested<Vec<sift_proto::readout::Readout>> {
    read_as("pack.tar", tar(members))
}

fn lone(name: &str, body: &[u8]) -> Vec<sift_proto::readout::Readout> {
    vec![listing("", &[name]), raw(name, body)]
}

#[test]
fn tar_and_gzip_files_in_any_case_are_kinds_that_nest() {
    let kind = |name: &str| Some((name.to_owned(), true));
    let found = |name: &str| sift_convert::kind(name).map(|read| (read.name, read.nests));
    for name in ["pack.tar", "pack.TAR", "pack.Tar"] {
        assert_eq!(found(name), kind("tar"), "{name}");
    }
    for name in ["a.gz", "a.GZ", "a.tar.gz", "a.tgz", "a.TGZ", "a.tGz"] {
        assert_eq!(found(name), kind("gzip"), "{name}");
    }
}

#[test]
fn a_tar_lists_every_file_and_reads_those_sift_knows_in_the_archives_order() -> Tested<()> {
    let members = [
        member(b'5', b"docs/", b""),
        file("docs/b.md", b"# Title\n"),
        file("song.mp3", b"ID3"),
        file("a.txt", b"Plain words\n"),
        member(0, b"old.txt", b"Old kind\n"),
        member(b'7', b"run.txt", b"Contiguous\n"),
    ];
    let expected = vec![
        listing("", &["docs/b.md", "song.mp3", "a.txt", "old.txt", "run.txt"]),
        raw("docs/b.md", b"# Title\n"),
        raw("a.txt", b"Plain words\n"),
        raw("old.txt", b"Old kind\n"),
        raw("run.txt", b"Contiguous\n"),
    ];
    assert_eq!(read_tar(&members)?, expected);
    Ok(())
}

#[test]
fn an_empty_tar_and_one_of_zero_bytes_give_one_readout_without_blocks() -> Tested<()> {
    assert_eq!(read_tar(&[])?, vec![listing("", &[])]);
    assert_eq!(read_as("pack.tar", Vec::new())?, vec![listing("", &[])]);
    Ok(())
}

#[test]
fn a_ustar_prefix_is_joined_and_a_leading_dot_slash_is_stripped() -> Tested<()> {
    let mut prefixed = header(b"note.txt", b'0', &crate::tarred_kit::octal(0), b"deep/er");
    prefixed.extend(file("./././dotted.txt", b"Dotted\n"));
    let expected = vec![
        listing("", &["deep/er/note.txt", "dotted.txt"]),
        raw("deep/er/note.txt", b""),
        raw("dotted.txt", b"Dotted\n"),
    ];
    assert_eq!(read_tar(&[prefixed])?, expected);
    Ok(())
}

#[test]
fn a_gnu_long_name_of_300_characters_names_the_next_file_only() -> Tested<()> {
    let long = format!("{}.txt", "n".repeat(296));
    let members = [long_name(&long), file("cut", b"Long\n"), file("after.txt", b"After\n")];
    let expected = vec![listing("", &[&long, "after.txt"]), raw(&long, b"Long\n"), raw("after.txt", b"After\n")];
    assert_eq!(read_tar(&members)?, expected);
    Ok(())
}

#[test]
fn a_pax_path_names_the_next_file_also_after_other_records() -> Tested<()> {
    let records = format!("{}{}", record("mtime", "1700000000.5"), record("path", "stated/name.txt"));
    let members = [
        pax(&record("path", "first.txt")),
        file("cut", b"1\n"),
        pax(&records),
        file("cut", b"2\n"),
        file("after.txt", b"3\n"),
    ];
    let expected = vec![
        listing("", &["first.txt", "stated/name.txt", "after.txt"]),
        raw("first.txt", b"1\n"),
        raw("stated/name.txt", b"2\n"),
        raw("after.txt", b"3\n"),
    ];
    assert_eq!(read_tar(&members)?, expected);
    Ok(())
}

#[test]
fn a_pax_header_without_a_path_leaves_the_name_as_it_was() -> Tested<()> {
    let untitled = pax(&record("mtime", "1700000000"));
    assert_eq!(read_tar(&[untitled.clone(), file("own.txt", b"1\n")])?, lone("own.txt", b"1\n"));
    let members = [long_name("long.txt"), untitled, file("cut", b"2\n")];
    assert_eq!(read_tar(&members)?, lone("long.txt", b"2\n"));
    Ok(())
}

#[test]
fn a_pax_header_with_unreadable_records_refuses_the_archive_and_one_without_records_is_passed_over() -> Tested<()> {
    for records in ["no length here", "99 path=far.txt\n", "1 path=short.txt\n", "x path=a\n"] {
        let refused = read_tar(&[pax(records), file("own.txt", b"1\n")]).err().map(|fault| fault.to_string());
        let wanted = "the file is not a readable archive: an extended header cannot be read";
        assert_eq!(refused.as_deref(), Some(wanted), "{records}");
    }
    assert_eq!(read_tar(&[pax("path=bare.txt\n"), file("own.txt", b"1\n")])?, lone("own.txt", b"1\n"));
    Ok(())
}

#[test]
fn names_outside_utf8_are_read_as_western_ones_and_stay_apart() -> Tested<()> {
    let members = [
        member(b'0', b"M\xfcller.txt", b"Menu\n"),
        member(b'0', b"M\xf6ller.txt", b"Tide\n"),
        file("Grüße.txt", b"Quay\n"),
    ];
    let expected = [
        listing("", &["Müller.txt", "Möller.txt", "Grüße.txt"]),
        raw("Müller.txt", b"Menu\n"),
        raw("Möller.txt", b"Tide\n"),
        raw("Grüße.txt", b"Quay\n"),
    ];
    assert_eq!(read_tar(&members)?, expected);
    Ok(())
}

#[test]
fn entries_that_are_no_files_are_passed_over_with_and_without_bytes() -> Tested<()> {
    for kind in *b"123456gKSV" {
        for body in [b"".as_slice(), b"some bytes of its own"] {
            let members = [member(kind, b"other.txt", body), file("kept.txt", b"Kept\n")];
            assert_eq!(read_tar(&members)?, lone("kept.txt", b"Kept\n"), "{kind} {}", body.len());
        }
    }
    Ok(())
}

#[test]
fn a_pax_size_record_states_the_size_of_the_next_file() -> Tested<()> {
    let mut sized = file("stated.txt", b"abc\n");
    resized(&mut sized, 0, &crate::tarred_kit::octal(0));
    let members = [pax(&record("size", "4")), sized, file("after.txt", b"After\n")];
    let expected =
        vec![listing("", &["stated.txt", "after.txt"]), raw("stated.txt", b"abc\n"), raw("after.txt", b"After\n")];
    assert_eq!(read_tar(&members)?, expected);
    Ok(())
}

#[test]
fn a_long_name_of_a_folder_or_link_does_not_name_the_file_after_it() -> Tested<()> {
    let folder = format!("{}/", "d".repeat(150));
    let link = format!("{}.txt", "l".repeat(150));
    for (kind, name) in [(b'5', &folder), (b'2', &link), (b'1', &link)] {
        let members = [long_name(name), member(kind, b"cut", b""), file("after.txt", b"After\n")];
        assert_eq!(read_tar(&members)?, lone("after.txt", b"After\n"), "{kind}");
    }
    Ok(())
}

#[test]
fn a_pax_path_of_a_folder_does_not_name_the_file_after_it() -> Tested<()> {
    let members = [pax(&record("path", "folder/")), member(b'5', b"cut", b""), file("after.txt", b"After\n")];
    assert_eq!(read_tar(&members)?, lone("after.txt", b"After\n"));
    Ok(())
}

#[test]
fn a_long_link_target_between_the_long_name_and_the_file_keeps_the_name() -> Tested<()> {
    let members = [long_name("kept-name.txt"), member(b'K', b"././@LongLink", b"target\0"), file("cut", b"1\n")];
    assert_eq!(read_tar(&members)?, lone("kept-name.txt", b"1\n"));
    Ok(())
}

#[test]
fn a_size_written_in_binary_is_read_and_a_size_of_zero_gives_an_empty_file() -> Tested<()> {
    let mut sized = file("big.txt", b"Binary size\n");
    resized(&mut sized, 0, &binary(12));
    let members = [sized, file("empty.txt", b""), file("kept.txt", b"Kept\n")];
    let expected = vec![
        listing("", &["big.txt", "empty.txt", "kept.txt"]),
        raw("big.txt", b"Binary size\n"),
        raw("empty.txt", b""),
        raw("kept.txt", b"Kept\n"),
    ];
    assert_eq!(read_tar(&members)?, expected);
    Ok(())
}

#[test]
fn tars_are_unfolded_to_a_depth_of_three_and_a_fourth_is_refused() -> Tested<()> {
    let deepest = plain(&[("d.txt", b"Deepest\n")]);
    let third = plain(&[("c.tar", &deepest)]);
    let second = plain(&[("b.tar", &third)]);
    let bytes = plain(&[("a.tar", &second), ("top.txt", b"Top\n")]);
    let expected = vec![
        listing("", &["a.tar", "top.txt"]),
        listing("a.tar", &["b.tar"]),
        listing("a.tar/b.tar", &["c.tar"]),
        refused("a.tar/b.tar/c.tar", TOO_DEEP),
        raw("top.txt", b"Top\n"),
    ];
    assert_eq!(read_as("pack.tar", bytes)?, expected);
    Ok(())
}

#[test]
fn every_gzip_is_a_layer_of_its_own() -> Tested<()> {
    let wrapped = gzip(&gzip(&gzip(b"Deep\n")));
    let bytes = plain(&[("a.md.gz.gz.gz", &wrapped)]);
    let expected = vec![
        listing("", &["a.md.gz.gz.gz"]),
        listing("a.md.gz.gz.gz", &["a.md.gz.gz"]),
        listing("a.md.gz.gz.gz/a.md.gz.gz", &["a.md.gz"]),
        refused("a.md.gz.gz.gz/a.md.gz.gz/a.md.gz", TOO_DEEP),
    ];
    assert_eq!(read_as("pack.tar", bytes)?, expected);
    Ok(())
}

#[test]
fn office_files_zips_and_mail_inside_a_tar_are_read_by_their_own_readers() -> Tested<()> {
    let document = word(&paragraph("Harbor plan"))?;
    let zipped = archive(&[("z.txt", b"Zipped\n")])?;
    let mail = b"From: Mara Quill <mara@example.org>\r\nSubject: Harbor\r\n\r\nWords.\r\n";
    let bytes = plain(&[("r.docx", &document), ("in.zip", &zipped), ("note.eml", mail)]);
    let mut expected = vec![
        listing("", &["r.docx", "in.zip", "note.eml"]),
        sourced(blocks("r.docx", vec![placed(1, Kind::Paragraph, "Harbor plan")]), &document),
        listing("in.zip", &["z.txt"]),
        raw("in.zip/z.txt", b"Zipped\n"),
    ];
    expected.extend(under("note.eml", read_mail(mail.to_vec())?));
    assert_eq!(read_as("pack.tar", bytes)?, expected);
    Ok(())
}

fn two_files() -> Vec<u8> {
    plain(&[("a.md", b"# A\n"), ("sub/b.txt", b"B\n")])
}

fn two_read() -> Vec<sift_proto::readout::Readout> {
    vec![listing("", &["a.md", "sub/b.txt"]), raw("a.md", b"# A\n"), raw("sub/b.txt", b"B\n")]
}

#[test]
fn a_tar_gz_and_a_tgz_give_what_the_tar_alone_gives() -> Tested<()> {
    assert_eq!(read_as("pack.tar", two_files())?, two_read());
    for name in ["pack.tar.gz", "pack.TAR.GZ", "pack.tgz", "pack.TGZ"] {
        assert_eq!(read_as(name, gzip(&two_files()))?, two_read(), "{name}");
    }
    Ok(())
}

#[test]
fn a_gzip_of_several_members_is_read_as_one_stream() -> Tested<()> {
    let bytes = two_files();
    let (first, second) = bytes.split_at_checked(700).ok_or("a split")?;
    let joined = [gzip(first), gzip(second)].concat();
    assert_eq!(read_as("pack.tar.gz", joined)?, two_read());
    Ok(())
}

#[test]
fn a_tar_gz_of_many_stored_blocks_is_read_whole() -> Tested<()> {
    let big = vec![b'w'; 200_000];
    let bytes = gzip(&plain(&[("big.txt", &big)]));
    assert_eq!(read_as("pack.tgz", bytes)?, lone("big.txt", &big));
    Ok(())
}

#[test]
fn a_tar_gz_inside_a_zip_holds_its_files_directly_below_it() -> Tested<()> {
    let bytes = archive(&[("in.tgz", &gzip(&two_files())), ("z.txt", b"Z\n")])?;
    let expected = vec![
        listing("", &["in.tgz", "z.txt"]),
        listing("in.tgz", &["a.md", "sub/b.txt"]),
        raw("in.tgz/a.md", b"# A\n"),
        raw("in.tgz/sub/b.txt", b"B\n"),
        raw("z.txt", b"Z\n"),
    ];
    assert_eq!(read_as("pack.zip", bytes)?, expected);
    Ok(())
}

#[test]
fn a_gzip_of_one_markdown_file_gives_it_under_the_name_without_gz() -> Tested<()> {
    assert_eq!(read_as("notes.md.gz", gzip(b"# Notes\n"))?, lone("notes.md", b"# Notes\n"));
    assert_eq!(read_as("notes.md.GZ", gzip(b""))?, lone("notes.md", b""));
    Ok(())
}

#[test]
fn a_gzip_of_a_file_sift_does_not_read_is_only_listed_and_not_unpacked() -> Tested<()> {
    let mut broken = gzip(b"binary");
    broken.truncate(12);
    for bytes in [gzip(b"binary"), broken, b"no gzip at all".to_vec()] {
        assert_eq!(read_as("blob.bin.gz", bytes)?, vec![listing("", &["blob.bin"])]);
    }
    Ok(())
}

#[test]
fn a_gzip_nested_in_folders_of_a_zip_names_its_file_below_itself() -> Tested<()> {
    let bytes = archive(&[("a/b/notes.md.gz", &gzip(b"# N\n"))])?;
    let expected = vec![
        listing("", &["a/b/notes.md.gz"]),
        listing("a/b/notes.md.gz", &["notes.md"]),
        raw("a/b/notes.md.gz/notes.md", b"# N\n"),
    ];
    assert_eq!(read_as("pack.zip", bytes)?, expected);
    Ok(())
}

#[test]
fn what_follows_a_packed_file_and_is_none_is_passed_over() -> Tested<()> {
    let padded = |bytes: &[u8], zeros: usize| [gzip(bytes), vec![0; zeros]].concat();
    let plainly = vec![listing("", &["notes.md"]), raw("notes.md", b"# Notes\n")];
    for zeros in [1, 511, 100_000] {
        assert_eq!(read_as("notes.md.gz", padded(b"# Notes\n", zeros))?, plainly, "{zeros}");
        let tarred = plain(&[("notes.md", b"# Notes\n")]);
        assert_eq!(read_as("pack.tar.gz", padded(&tarred, zeros))?, plainly, "{zeros} behind a tar");
    }
    let two = [gzip(b"# No"), gzip(b"tes\n"), vec![0; 9]].concat();
    assert_eq!(read_as("notes.md.gz", two)?, plainly);
    for other in [b"\n".as_slice(), b"\0\0the rest of a file", b"-----BEGIN SIGNATURE-----"] {
        assert_eq!(read_as("notes.md.gz", [gzip(b"# Notes\n"), other.to_vec()].concat())?, plainly, "{other:?}");
    }
    let more = gzip(b"more\n");
    let torn = [gzip(b"# Notes\n").as_slice(), more.get(..6).unwrap_or_default()].concat();
    assert_eq!(refusal_of("notes.md.gz", torn)?, "cannot be unpacked: unexpected end of file");
    Ok(())
}
