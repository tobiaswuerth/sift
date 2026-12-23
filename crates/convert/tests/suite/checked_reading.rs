const fn reading() -> &'static str {
    if cfg!(mail_parser_checked_str) { "every text is checked" } else { "texts are trusted" }
}

#[test]
fn the_mail_library_is_built_to_check_every_text_it_hands_out() {
    assert_eq!(reading(), "every text is checked", "a build without the compiler flag of .cargo/config.toml");
}
