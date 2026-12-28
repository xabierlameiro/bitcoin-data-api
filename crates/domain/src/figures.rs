//! Figures as text, the way the model has always been given them.

/// With as many decimals as asked. Half goes away from zero, and only an exact
/// half: 1.005 is stored a little below and gives 1.00.
pub fn fixed(value: f64, decimals: usize) -> String {
    // Enough digits for any value above 1e-10 to be written in full.
    const EXACT: usize = 90;
    round(&format!("{value:.EXACT$}"), decimals)
}

/// `1,148,726.5`: at most as many decimals as asked, from the shortest text that
/// gives the figure back, so 1.005 gives 1.01.
pub fn grouped(value: f64, decimals: usize) -> String {
    let rounded = round(&value.to_string(), decimals);
    let (whole, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
    let digits = whole.trim_start_matches('-');
    let mut text = whole[..whole.len() - digits.len()].to_owned();
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    match fraction.trim_end_matches('0') {
        "" => text,
        fraction => format!("{text}.{fraction}"),
    }
}

/// `+3.15`, `-2.00`. Zero has no sign.
pub fn signed(value: f64, decimals: usize) -> String {
    let sign = if value > 0.0 { "+" } else { "" };
    format!("{sign}{}", fixed(value, decimals))
}

/// A decimal text to fewer decimals.
fn round(text: &str, decimals: usize) -> String {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = whole.trim_start_matches('-');
    let sign = &whole[..whole.len() - digits.len()];
    let goes_up = fraction
        .as_bytes()
        .get(decimals)
        .is_some_and(|digit| *digit >= b'5');
    let mut kept: Vec<u8> = digits
        .bytes()
        .chain(
            fraction
                .bytes()
                .chain(std::iter::repeat(b'0'))
                .take(decimals),
        )
        .collect();
    if goes_up {
        let nines = kept
            .iter()
            .rev()
            .take_while(|digit| **digit == b'9')
            .count();
        let (before, last) = kept.split_at_mut(digits.len() + decimals - nines);
        last.fill(b'0');
        match before.last_mut() {
            Some(digit) => *digit += 1,
            None => kept.insert(0, b'1'),
        }
    }
    let point = kept.len() - decimals;
    let text = |digits: &[u8]| digits.iter().copied().map(char::from).collect::<String>();
    let (whole, fraction) = (text(&kept[..point]), text(&kept[point..]));
    if decimals == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each one as `toFixed` gives it.
    #[test]
    fn a_half_goes_away_from_zero_only_if_it_is_exact() {
        for (value, decimals, text) in [
            (0.125, 2, "0.13"),
            (-0.125, 2, "-0.13"),
            (2.5, 0, "3"),
            (1.005, 2, "1.00"),
            (1.45, 1, "1.4"),
            (9.995, 2, "9.99"),
            (99.999, 2, "100.00"),
            (999.5, 0, "1000"),
            (0.0, 2, "0.00"),
            (-0.001, 2, "-0.00"),
            (0.01, 4, "0.0100"),
            (23_623.4, 0, "23623"),
            (1e-9, 4, "0.0000"),
        ] {
            assert_eq!(fixed(value, decimals), text, "{value}");
        }
    }

    /// Each one as `toLocaleString("en-US")` gives it.
    #[test]
    fn thousands_are_grouped() {
        for (value, decimals, text) in [
            (46_732.0, 2, "46,732"),
            (45_264.5, 2, "45,264.5"),
            (1.005, 2, "1.01"),
            (999.999, 2, "1,000"),
            (1_148_726.0, 0, "1,148,726"),
            (-1_234.56, 1, "-1,234.6"),
            (91_939.0, 3, "91,939"),
            (100.0, 0, "100"),
        ] {
            assert_eq!(grouped(value, decimals), text, "{value}");
        }
    }

    #[test]
    fn only_a_gain_has_a_plus() {
        assert_eq!(signed(3.149, 2), "+3.15");
        assert_eq!(signed(-2.0, 2), "-2.00");
        assert_eq!(signed(0.0, 2), "0.00");
    }
}
