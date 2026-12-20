//! The `<number><unit>` grammar shared by `--min-age` and `--min-size`.
//!
//! Both values split their input the same way; keeping one copy means a fix to
//! the grammar (whitespace, case, overflow) reaches both instead of only the
//! parser someone remembered to edit. Each caller still owns its unit table and
//! its error message, which names its own accepted units.

/// Split `<number><unit>` into the number and the unit text.
///
/// Returns `None` when the number is missing or does not fit in a `u64`, so
/// callers report their own "invalid value" message. The unit is returned as
/// written, empty when the input is only digits.
pub fn split_number_unit(input: &str) -> Option<(u64, &str)> {
    let trimmed = input.trim();
    // `find` stops at the first non-digit, so the number is never confused with
    // a sign or a decimal point that `u64::from_str` would otherwise handle
    // differently from the unit table.
    let (digits, unit) = trimmed.split_at(
        trimmed
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(trimmed.len()),
    );
    digits.parse().ok().map(|value| (value, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_followed_by_a_unit_is_split_into_both() {
        assert_eq!(split_number_unit(" 12h "), Some((12, "h")));
    }

    #[test]
    fn digits_without_a_unit_leave_the_unit_empty() {
        assert_eq!(split_number_unit("0"), Some((0, "")));
    }

    #[test]
    fn a_missing_number_is_rejected() {
        assert_eq!(split_number_unit("h"), None);
        assert_eq!(split_number_unit(""), None);
    }

    #[test]
    fn a_number_too_large_for_u64_is_rejected() {
        assert_eq!(split_number_unit("99999999999999999999999d"), None);
    }
}
