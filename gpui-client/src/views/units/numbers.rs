//! Numbers as the unit database writes them: grouped by thousands with a thin
//! space, or shortened to `1.5k` where that is shorter.

/// `value` with at most `decimals` decimals.
pub fn round(value: f64, decimals: i32) -> f64 {
    let scale = 10f64.powi(decimals);
    // Half up, as JavaScript's `Math.round`, also below zero.
    (value * scale + 0.5).floor() / scale
}

pub fn grouped(value: f64) -> String {
    let text = value.to_string();
    let (sign, digits) = text
        .strip_prefix('-')
        .map_or(("", text.as_str()), |digits| ("-", digits));
    let (whole, rest) = digits
        .find('.')
        .map_or((digits, ""), |point| digits.split_at(point));
    let mut result = sign.to_owned();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            result.push('\u{202f}');
        }
        result.push(digit);
    }
    result + rest
}

/// `1500` as `1.5k`, `12345` as `12 345`: whichever is shorter.
pub fn short(value: f64) -> String {
    let value = round(value, 3);
    let long = grouped(value);
    let scaled = [(1e9, "B"), (1e6, "M"), (1e3, "k")]
        .into_iter()
        .find(|(size, _)| value >= *size)
        .map(|(size, unit)| format!("{}{unit}", round(value / size, 6)));
    match scaled {
        Some(scaled) if scaled.chars().count() < long.chars().count() => scaled,
        _ => long,
    }
}

/// Fewer decimals the larger the number.
pub fn compact(value: f64) -> String {
    let decimals = if value >= 1000. {
        0
    } else if value >= 100. {
        1
    } else {
        2
    };
    grouped(round(value, decimals))
}

pub fn plain(value: f64) -> String {
    grouped(round(value, 3))
}

/// `90` seconds as `1m 30s`.
pub fn minutes(seconds: f64) -> String {
    let whole = (seconds / 60.).floor();
    let rest = round(seconds % 60., 1);
    if whole > 0. {
        format!("{whole}m {rest}s")
    } else {
        format!("{rest}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_the_short_way() {
        assert_eq!(grouped(1234567.5), "1\u{202f}234\u{202f}567.5");
        assert_eq!(grouped(-1000.), "-1\u{202f}000");
        assert_eq!(short(1500.), "1.5k");
        assert_eq!(short(12345.), "12\u{202f}345");
        assert_eq!(short(2_000_000.), "2M");
        assert_eq!(short(24.), "24");
        assert_eq!(compact(4429.4), "4\u{202f}429");
        assert_eq!(compact(0.4286), "0.43");
        assert_eq!(minutes(90.), "1m 30s");
        assert_eq!(minutes(12.5), "12.5s");
    }
}
