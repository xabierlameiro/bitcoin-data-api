//! Figures as text, as the model is given them.

pub fn fixed(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

/// `1,148,726.5`: with at most as many decimals as asked.
pub fn grouped(value: f64, decimals: usize) -> String {
    let rounded = fixed(value.abs(), decimals);
    let (whole, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
    let mut text = if value < 0.0 { "-" } else { "" }.to_owned();
    for (index, digit) in whole.char_indices() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_are_grouped() {
        for (value, decimals, text) in [
            (46_732.0, 2, "46,732"),
            (45_264.5, 2, "45,264.5"),
            (999.999, 2, "1,000"),
            (1_148_726.0, 0, "1,148,726"),
            (-1_234.56, 1, "-1,234.6"),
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
