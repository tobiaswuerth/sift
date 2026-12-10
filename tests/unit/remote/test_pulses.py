from sift.remote.pulses import Pulse, Pulses

LAPTOP = "https://192.0.2.7:8767"
DESKTOP = "https://192.0.2.8:8767"


def test_a_machine_never_pinged_is_not_silent() -> None:
    assert Pulses().silence(LAPTOP) is None


def test_one_missed_ping_alone_does_not_make_a_machine_silent() -> None:
    pulses = Pulses()
    pulses.missed(LAPTOP, "timed out")
    assert pulses.silence(LAPTOP) is None


def test_a_machine_that_missed_its_last_two_pings_is_silent_with_the_last_reason() -> None:
    pulses = Pulses()
    pulses.missed(LAPTOP, "timed out")
    pulses.missed(LAPTOP, "No route to host")
    assert pulses.silence(LAPTOP) == "has not answered the last 2 pings: No route to host"
    pulses.missed(LAPTOP, "No route to host")
    assert pulses.silence(LAPTOP) == "has not answered the last 3 pings: No route to host"
    assert pulses.silence(DESKTOP) is None


def test_one_answered_ping_makes_a_silent_machine_heard_again() -> None:
    pulses = Pulses()
    pulses.missed(LAPTOP, "timed out")
    pulses.missed(LAPTOP, "timed out")
    pulses.answered(LAPTOP)
    pulses.missed(LAPTOP, "timed out")
    assert pulses.silence(LAPTOP) is None


def test_machines_no_longer_pinged_are_forgotten() -> None:
    pulses = Pulses()
    for address in (LAPTOP, DESKTOP):
        pulses.missed(address, "timed out")
        pulses.missed(address, "timed out")
    pulses.kept([DESKTOP])
    assert (pulses.silence(LAPTOP), pulses.silence(DESKTOP) is not None) == (None, True)


def test_a_machine_that_knows_no_pings_is_heard_and_not_pinged_again_until_forgotten() -> None:
    pulses = Pulses()
    pulses.missed(LAPTOP, "timed out")
    pulses.missed(LAPTOP, "timed out")
    pulses.answered(LAPTOP, knows_pings=False)
    assert (pulses.silence(LAPTOP), pulses.knows_pings(LAPTOP), pulses.knows_pings(DESKTOP)) == (None, False, True)
    pulses.kept([])
    assert pulses.knows_pings(LAPTOP)


def test_an_answer_is_kept_with_its_round_trip_and_time_through_the_pings_missed_after_it() -> None:
    pulses = Pulses()
    pulses.answered(LAPTOP, round_trip=0.003, at=10.0)
    heard = pulses.of(LAPTOP)
    pulses.missed(LAPTOP, "timed out")
    assert (heard, pulses.of(LAPTOP)) == (
        Pulse(round_trip=0.003, heard_at=10.0),
        Pulse(1, "timed out", knows_pings=True, round_trip=0.003, heard_at=10.0),
    )
    assert pulses.of(DESKTOP) == Pulse()
