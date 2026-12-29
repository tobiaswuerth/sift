use crate::scenarios::killed_writes;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn assert_killed_writes(offset: u64, stride: u64) -> Tested {
    let killed = killed_writes(offset, &mut || stride)?;
    assert!(killed > 10, "only {killed} writes were killed");
    Ok(())
}

#[test]
fn a_sync_with_an_encoder_killed_at_every_fourth_write_from_the_first_leaves_a_state_the_next_sync_completes() -> Tested
{
    assert_killed_writes(0, 4)
}

#[test]
fn a_sync_with_an_encoder_killed_at_every_fourth_write_from_the_second_leaves_a_state_the_next_sync_completes() -> Tested
{
    assert_killed_writes(1, 4)
}

#[test]
fn a_sync_with_an_encoder_killed_at_every_fourth_write_from_the_third_leaves_a_state_the_next_sync_completes() -> Tested
{
    assert_killed_writes(2, 4)
}

#[test]
fn a_sync_with_an_encoder_killed_at_every_fourth_write_from_the_fourth_leaves_a_state_the_next_sync_completes() -> Tested
{
    assert_killed_writes(3, 4)
}
