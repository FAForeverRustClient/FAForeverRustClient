//! Split the organiser's reward prose into placements and surrounding notes.

pub(super) struct Reward {
    pub place: u32,
    pub top: bool,
    pub cash: String,
    pub rest: String,
}

fn heading_marker(marker: &str) -> bool {
    (1..=6).contains(&marker.len()) && marker.bytes().all(|c| c == b'#')
}

fn placement(line: &str) -> Option<(u32, bool, &str)> {
    let lower = line.to_ascii_lowercase();
    let top = lower.starts_with("top");
    let offset = if top {
        line.len() - line[3..].trim_start().len()
    } else {
        0
    };
    let digit_count = lower[offset..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    let separator =
        |c: char| c.is_whitespace() || matches!(c, ':' | '-' | ')' | '\u{2013}' | '\u{2014}');
    if (1..=2).contains(&digit_count) {
        let end = offset + digit_count;
        let place = line[offset..end]
            .parse::<u32>()
            .ok()
            .filter(|place| *place > 0)?;
        let mut tail = &lower[end..];
        if !top {
            if let Some(suffix) = ["st", "nd", "rd", "th", "."]
                .into_iter()
                .find(|suffix| tail.starts_with(suffix))
            {
                tail = &tail[suffix.len()..];
            } else if !tail.starts_with(char::is_whitespace)
                || !tail.trim_start().starts_with("place")
            {
                return None;
            }
            if let Some(after) = tail
                .trim_start()
                .strip_prefix("place")
                .filter(|after| after.starts_with(separator))
            {
                tail = after;
            }
        }
        let rest = line[line.len() - tail.len()..].trim_start_matches(separator);
        return (!rest.is_empty()).then_some((place, top, rest));
    }
    for (name, place) in [
        ("winner", 1),
        ("champion", 1),
        ("first", 1),
        ("runner up", 2),
        ("runner-up", 2),
        ("runnerup", 2),
        ("second", 2),
        ("third", 3),
    ] {
        if lower.strip_prefix(name).is_some_and(|tail| {
            tail.trim_start()
                .starts_with([':', '-', '\u{2013}', '\u{2014}'])
        }) {
            let rest = line[name.len()..].trim_start_matches(separator);
            return (!rest.is_empty()).then_some((place, false, rest));
        }
    }
    None
}

fn cash_span(text: &str) -> Option<std::ops::Range<usize>> {
    let currency = |c| matches!(c, '$' | '\u{20ac}' | '\u{20bd}');
    for (start, c) in text.char_indices() {
        let amount = if currency(c) {
            text[start + c.len_utf8()..].trim_start()
        } else if c.is_ascii_digit() {
            &text[start..]
        } else {
            continue;
        };
        if !amount.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let digits = amount
            .bytes()
            .take_while(|c| c.is_ascii_digit() || matches!(c, b'.' | b','))
            .count();
        let end = text.len() - amount.len() + digits;
        if currency(c) {
            return Some(start..end);
        }
        let suffix = text[end..].trim_start();
        let symbol = suffix
            .chars()
            .next()
            .filter(|c| currency(*c))
            .map(char::len_utf8);
        let code = suffix.get(..3).filter(|code| {
            ["usd", "eur", "rub"]
                .iter()
                .any(|currency| code.eq_ignore_ascii_case(currency))
                && !suffix[3..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
        });
        if let Some(len) = symbol.or(code.map(str::len)) {
            return Some(start..text.len() - suffix.len() + len);
        }
    }
    None
}

pub(super) fn split(text: &str, total: &str) -> (Vec<Reward>, String) {
    let mut places = Vec::new();
    let mut notes = Vec::new();
    for line in text.lines() {
        let plain = line.replace("**", "").replace("__", "");
        let plain = plain.trim();
        let marker = plain.split_whitespace().next().unwrap_or_default();
        let heading = heading_marker(marker);
        let plain = if heading || matches!(marker, "-" | "*" | "\u{2022}") {
            plain[marker.len()..].trim_start()
        } else {
            plain
        };
        if let Some((place, top, body)) = placement(plain) {
            let (cash, rest) = cash_span(body).map_or_else(
                || (String::new(), body.to_owned()),
                |span| {
                    let before = &body[..span.start];
                    let after = &body[span.end..];
                    let rest = if let (Some(left), Some(right)) = (
                        before.trim_end().strip_suffix('+'),
                        after.trim_start().strip_prefix('+'),
                    ) {
                        format!("{} + {}", left.trim_end(), right.trim_start())
                    } else {
                        format!("{before}{after}")
                    };
                    (body[span].to_owned(), rest)
                },
            );
            let rest = rest.trim_matches(|c: char| {
                c.is_whitespace() || matches!(c, '+' | ',' | '&' | '-' | '\u{2013}' | '\u{2014}')
            });
            places.push(Reward {
                place,
                top,
                cash,
                rest: rest.to_owned(),
            });
        } else if !heading || plain.split_whitespace().count() > 2 {
            notes.push(line);
        }
    }
    let lower = text.to_ascii_lowercase();
    if places.is_empty()
        && !total.is_empty()
        && (lower.contains("winner takes it all") || lower.contains("winner takes all"))
    {
        places.push(Reward {
            place: 1,
            top: false,
            cash: total.to_owned(),
            rest: String::new(),
        });
    }
    (places, notes.join("\n").trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reward_split_keeps_placements_cash_and_notes() {
        let (placed, notes) = split("## Prizes\n**1st:** $250 + Winner avatar\n2nd place: Face + $150\n3rd: Logo\nTop 4 qualify\n8 players minimum", "$400");
        let fields = placed
            .iter()
            .map(|r| (r.place, r.top, r.cash.as_str(), r.rest.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            fields,
            [
                (1, false, "$250", "Winner avatar"),
                (2, false, "$150", "Face"),
                (3, false, "", "Logo"),
                (4, true, "", "qualify")
            ]
        );
        assert_eq!(notes, "8 players minimum");
        let (winner, notes) = split("The winner takes it all.", "$75");
        assert_eq!(winner[0].cash, "$75");
        assert_eq!(notes, "The winner takes it all.");
        assert!(split("Avatars for the winners", "$150").0.is_empty());
        assert_eq!(
            split("1st: avatar + 50 EUR + trophy", "").0[0].rest,
            "avatar + trophy"
        );
    }
}
