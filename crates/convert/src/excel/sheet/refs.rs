use super::super::grid::Spot;
use crate::fault::ConvertFault;

pub(super) fn positive(text: &str, what: &str) -> Result<usize, ConvertFault> {
    let value = match text.trim().parse::<usize>() {
        Ok(value) => value,
        Err(error) => {
            return Err(ConvertFault::Refused(format!(
                "{what} names `{text}`, which the converter cannot read: {error}"
            )));
        }
    };
    if value == 0 {
        return Err(ConvertFault::Refused(format!("{what} names `{text}`, which the converter cannot read")));
    }
    Ok(value)
}

pub(super) fn parse_spot(text: &str) -> Result<Spot, ConvertFault> {
    let trimmed = text.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    let split = chars.iter().position(char::is_ascii_digit);
    let Some(split) = split else {
        return Err(bad_spot(trimmed));
    };
    let mut column = 0_usize;
    for letter in chars.iter().take(split) {
        let upper = letter.to_ascii_uppercase();
        let code = u32::from(upper);
        if !upper.is_ascii_uppercase() {
            return Err(bad_spot(trimmed));
        }
        let digit = usize::try_from(code.saturating_sub(u32::from('A'))).unwrap_or(0);
        column = column
            .checked_mul(26)
            .and_then(|value| value.checked_add(digit.saturating_add(1)))
            .ok_or_else(|| bad_spot(trimmed))?;
    }
    if column == 0 {
        return Err(bad_spot(trimmed));
    }
    let digits: String = chars.iter().skip(split).collect();
    let row = positive(&digits, "a cell")?;
    Ok(Spot { row, column })
}

fn bad_spot(text: &str) -> ConvertFault {
    ConvertFault::Refused(format!(
        "a cell or merged range names the position `{text}`, which the converter cannot read"
    ))
}
