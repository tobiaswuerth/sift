use sift_core::fields::{DateParts, date_like, dated};

#[test]
fn dates_are_recognised_by_their_marks_and_length() {
    assert!(date_like("2024-05"));
    assert!(date_like("2024-05-17t10:30"));
    assert!(!date_like("2024-1"));
    assert!(!date_like("2024-05-17z"));
}

#[test]
fn a_time_alone_and_a_day_without_its_time_are_no_dates() {
    for text in ["08:30:00", "2024-05-17t", "t10:30:00", "-2024-05"] {
        assert!(!date_like(text), "{text}");
    }
    assert!(date_like("2024-05-17t10"));
}

#[test]
fn a_moment_with_a_zone_or_a_fraction_is_a_date_by_its_written_parts() {
    let written = Some(DateParts { day: "2024-05-17", time: "10:30:00" });
    for end in ["z", "+02:00", "-0500", "+02", ".5", ".123z", ".123456-05:00"] {
        assert_eq!(dated(&format!("2024-05-17t10:30:00{end}")), written, "{end}");
    }
    for end in ["z", "zz", "+", "+2:0:0", "+0a", ".", ".z", ".5.5", "+01+02", "z+01"] {
        assert_eq!(dated(&format!("2024-05-17t{end}")), None, "{end}");
    }
    for end in ["zz", "+", "+2:0:0", "+0a", ".", ".z", ".5.5", "+01+02", "z+01"] {
        assert_eq!(dated(&format!("2024-05-17t10:30:00{end}")), None, "{end}");
    }
}

#[test]
fn a_time_may_follow_a_whole_day_after_a_space() {
    let written = Some(DateParts { day: "2024-05-17", time: "08:00:00" });
    for rest in [" 08:00:00", "  08:00:00", " 08:00:00z", " 08:00:00 z", " 08:00:00 +0200", " 08:00:00.250 -05:00"] {
        let text = format!("2024-05-17{rest}");
        assert_eq!((dated(&text), date_like(&text)), (written, true), "{text}");
    }
    assert_eq!(dated("2024-05-17t08:00:00 +0200"), written);
    for text in [
        "2024-05-17 ",
        "2024-05-17 8",
        "2024-05-17 at 8:00",
        "2024-05-17 08:00 to 09:00",
        "2024-05-17 08:00:00 utc",
        "2024-05 08:00",
        "2024 08:00",
        "12 30",
        "1984 2001",
        "3 4:5",
        "room 12:30",
    ] {
        assert_eq!((dated(text), date_like(text)), (None, false), "{text}");
    }
}
