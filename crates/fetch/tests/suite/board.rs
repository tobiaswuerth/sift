use sift_fetch::board::{Board, sized};
use sift_fetch::progress::{Arrived, Headway, Onlooker};
use sift_fetch::screen::{Paint, Screen};

use crate::support::Tried;

const MEGABYTE: u64 = 1_000_000;

const fn arriving(load: &str, held: u64, rate: u64) -> Arrived<'_> {
    let [held, rate] = [held.saturating_mul(MEGABYTE), rate.saturating_mul(MEGABYTE)];
    Arrived { load, held, length: 400 * MEGABYTE, rate, headway: Headway::Arriving }
}

fn shown(screen: Screen, steps: &[Arrived<'_>]) -> Tried<String> {
    let mut written = Vec::new();
    let mut board = Board::new(&mut written, screen);
    for step in steps {
        board.tell(step);
    }
    Ok(String::from_utf8(written)?)
}

#[test]
fn where_nothing_can_be_drawn_each_load_says_a_line_for_every_tenth_that_arrived() -> Tried<()> {
    let steps = [
        arriving("words", 0, 0),
        arriving("words", 39, 10),
        arriving("words", 40, 10),
        arriving("ranks", 0, 0),
        arriving("words", 79, 10),
        arriving("words", 160, 1),
        Arrived { headway: Headway::Stopped, ..arriving("ranks", 20, 10) },
        Arrived { headway: Headway::Whole, ..arriving("words", 400, 10) },
    ];
    let said = "words: 0 % of 400.0 MB\n\
                words: 10 % of 400.0 MB, 10.0 MB/s, 36 s left\n\
                ranks: 0 % of 400.0 MB\n\
                words: 40 % of 400.0 MB, 1.0 MB/s, 4 min left\n\
                ranks: stopped at 5 % of 400.0 MB\n\
                words: all 400.0 MB are here\n";
    assert_eq!(shown(Screen::Lines, &steps)?, said);
    Ok(())
}

#[test]
fn the_time_left_is_told_in_seconds_below_two_minutes_and_in_minutes_from_there() -> Tried<()> {
    for (held, left) in [(162, "119 s left"), (160, "2 min left"), (158, "3 min left")] {
        let said = shown(Screen::Lines, &[arriving("words", held, 2)])?;
        assert!(said.ends_with(&format!(", 2.0 MB/s, {left}\n")), "{said}");
    }
    Ok(())
}

#[test]
fn a_terminal_keeps_one_bar_for_each_load_and_one_for_all_of_them() -> Tried<()> {
    let steps = [
        arriving("words", 0, 0),
        arriving("ranks", 100, 10),
        arriving("words", 200, 20),
        Arrived { headway: Headway::Whole, ..arriving("words", 400, 20) },
        Arrived { headway: Headway::Stopped, ..arriving("ranks", 120, 10) },
    ];
    let bars = [
        "  words                      [..............]   0 %              \n",
        "\u{1b}[1A\u{1b}[J",
        "  words                      [..............]   0 %              \n",
        "  ranks                      [###...........]  25 %   10.0 MB/s  30 s left\n",
        "  in all                     [#.............]  12 %   10.0 MB/s  70 s left\n",
        "\u{1b}[3A\u{1b}[J",
        "  words                      [#######.......]  50 %   20.0 MB/s  10 s left\n",
        "  ranks                      [###...........]  25 %   10.0 MB/s  30 s left\n",
        "  in all                     [#####.........]  37 %   30.0 MB/s  16 s left\n",
        "\u{1b}[3A\u{1b}[J",
        "  words                      [##############] 100 %    400.0 MB  here\n",
        "  ranks                      [###...........]  25 %   10.0 MB/s  30 s left\n",
        "  in all                     [########......]  62 %   10.0 MB/s  30 s left\n",
        "\u{1b}[3A\u{1b}[J",
        "  words                      [##############] 100 %    400.0 MB  here\n",
        "  ranks                      [####..........]  30 %    400.0 MB  stopped\n",
    ];
    assert_eq!(shown(Screen::Drawn, &steps)?, bars.concat());
    Ok(())
}

#[test]
fn the_line_for_all_is_whole_once_every_load_is() -> Tried<()> {
    let whole = |load| Arrived { headway: Headway::Whole, ..arriving(load, 400, 20) };
    let said = shown(Screen::Drawn, &[whole("words"), whole("ranks")])?;
    assert!(said.ends_with("  in all                     [##############] 100 %    800.0 MB  here\n"), "{said}");
    Ok(())
}

#[test]
fn a_bar_is_coloured_by_how_its_load_fares_where_colour_is_wanted() -> Tried<()> {
    let faring = |headway| shown(Screen::Coloured, &[Arrived { headway, ..arriving("words", 400, 1) }]);
    let bar = |code: &str| format!("[\u{1b}[{code}m##############\u{1b}[0m]");
    for (headway, code) in [(Headway::Arriving, "36"), (Headway::Whole, "32"), (Headway::Stopped, "31")] {
        assert!(faring(headway)?.contains(&bar(code)), "{headway:?}");
    }
    let painted = [Paint::Strong, Paint::Faint].map(|paint| Screen::Coloured.painted(paint, "sift"));
    assert_eq!(painted, ["\u{1b}[1msift\u{1b}[0m", "\u{1b}[2msift\u{1b}[0m"]);
    assert_eq!([Screen::Lines, Screen::Drawn].map(|screen| screen.painted(Paint::Bad, "sift")), ["sift", "sift"]);
    Ok(())
}

#[test]
fn a_load_of_no_bytes_is_whole_and_sizes_change_their_unit_at_a_thousand_megabytes() -> Tried<()> {
    let empty = Arrived { length: 0, ..arriving("nothing", 0, 0) };
    assert_eq!(shown(Screen::Lines, &[empty])?, "nothing: 100 % of 0.0 MB\n");
    let bytes = [0, 99_999, 7_512_345, 999_999_999, 1_000_000_000, 1_420_000_000];
    assert_eq!(bytes.map(sized), ["0.0 MB", "0.0 MB", "7.5 MB", "999.9 MB", "1.0 GB", "1.5 GB"]);
    Ok(())
}
