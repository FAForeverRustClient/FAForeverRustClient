//! Split the organiser's reward prose into the placements of each bracket and the
//! notes around them.

use super::prose::{bold_line, take_pictures, Picture};

/// The placements under one heading: a bracket, a division or the whole event.
#[derive(Default)]
pub(super) struct RewardGroup {
    /// Empty where the event has one list of rewards and no name for it.
    pub title: String,
    /// What is said about all of them, such as what the picture is.
    pub note: String,
    pub pictures: Vec<Picture>,
    pub places: Vec<Reward>,
}

/// A group while it is read. Without a placement it turns out to be prose, so
/// its lines are kept as they were typed.
#[derive(Default)]
struct Draft<'a> {
    heading: Option<(&'a str, bool)>,
    lines: Vec<&'a str>,
    places: Vec<Reward>,
    closed: bool,
}

impl<'a> Draft<'a> {
    fn finish(self, groups: &mut Vec<RewardGroup>, notes: &mut Vec<&'a str>) {
        if self.places.is_empty() {
            if let Some((line, marked)) = self.heading {
                if !marked || plain(line).split_whitespace().count() > 2 {
                    notes.push(line);
                }
            }
            notes.extend(self.lines);
            return;
        }
        let (title, mut pictures) = take_pictures(
            &self
                .heading
                .map_or_else(String::new, |(line, _)| plain(line)),
        );
        let title = title.trim().trim_end_matches(':').trim();
        // "Polar League (avatar for winning team)"
        let (title, aside) = match title.split_once('(') {
            Some((name, aside)) if !name.trim().is_empty() && aside.ends_with(')') => {
                (name.trim(), aside.trim_end_matches(')').trim())
            }
            _ => (title, ""),
        };
        let (text, more) = take_pictures(&self.lines.join("\n"));
        pictures.extend(more);
        groups.push(RewardGroup {
            title: title.to_owned(),
            note: format!("{aside}\n{}", text.trim()).trim().to_owned(),
            pictures,
            places: self.places,
        });
    }
}

/// A line without the marks of bold text, headings and lists.
fn plain(line: &str) -> String {
    let line = line.replace("**", "").replace("__", "");
    let line = line.trim();
    let marker = line.split_whitespace().next().unwrap_or_default();
    if heading_marker(marker) || matches!(marker, "-" | "*" | "\u{2022}") {
        line[marker.len()..].trim_start().to_owned()
    } else {
        line.to_owned()
    }
}

pub(super) struct Reward {
    pub place: u32,
    pub top: bool,
    pub cash: String,
    pub rest: String,
    pub pictures: Vec<Picture>,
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

pub(super) fn split(text: &str, total: &str) -> (Vec<RewardGroup>, String) {
    let mut groups = Vec::new();
    let mut notes = Vec::new();
    let mut draft = Draft::default();
    for line in text.lines() {
        let marked = heading_marker(line.split_whitespace().next().unwrap_or_default());
        let plain = plain(line);
        if let Some((place, top, body)) = placement(&plain) {
            draft.places.push(reward(place, top, body));
            draft.closed = false;
        } else if marked || bold_line(line).is_some() {
            std::mem::take(&mut draft).finish(&mut groups, &mut notes);
            draft.heading = Some((line, marked));
        } else if draft.heading.is_none() || draft.closed {
            notes.push(line);
        } else if line.trim().is_empty() {
            // After a gap, what follows a list is no longer about the list.
            draft.closed = !draft.places.is_empty();
            draft.lines.push(line);
        } else {
            draft.lines.push(line);
        }
    }
    draft.finish(&mut groups, &mut notes);
    let mut notes = notes.join("\n").trim().to_owned();
    if let [only] = groups.as_mut_slice() {
        // "Prizes" over the only list says what the panel says already.
        if only.title.split_whitespace().count() <= 2 {
            only.title.clear();
            let note = std::mem::take(&mut only.note);
            notes = format!("{note}\n\n{notes}").trim().to_owned();
        }
    }
    let lower = text.to_ascii_lowercase();
    if groups.is_empty()
        && !total.is_empty()
        && (lower.contains("winner takes it all") || lower.contains("winner takes all"))
    {
        groups.push(RewardGroup {
            places: vec![Reward {
                place: 1,
                top: false,
                cash: total.to_owned(),
                rest: String::new(),
                pictures: Vec::new(),
            }],
            ..Default::default()
        });
    }
    (groups, notes)
}

fn reward(place: u32, top: bool, body: &str) -> Reward {
    let (body, pictures) = take_pictures(body);
    let (cash, rest) = cash_span(&body).map_or_else(
        || (String::new(), body.clone()),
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
    Reward {
        place,
        top,
        cash,
        rest: rest.to_owned(),
        pictures,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reward_split_keeps_placements_cash_and_notes() {
        let (placed, notes) = split("## Prizes\n**1st:** $250 + Winner avatar\n2nd place: Face + $150\n3rd: Logo\nTop 4 qualify\n8 players minimum", "$400");
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].title, "");
        let fields = placed[0]
            .places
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
        assert_eq!(winner[0].places[0].cash, "$75");
        assert_eq!(notes, "The winner takes it all.");
        assert!(split("Avatars for the winners", "$150").0.is_empty());
        assert_eq!(
            split("1st: avatar + 50 EUR + trophy", "").0[0].places[0].rest,
            "avatar + trophy"
        );
    }

    #[test]
    fn each_bracket_keeps_its_own_rewards_and_picture() {
        let (groups, notes) = split(
            "## Polar League  ![image](/desc-images/a.png) (avatar for winning team)\n\n**1st:** $1000 \n**2nd:** $500\n\n##  Snow League  ![image](/desc-images/b.png)\n\n**1st:** $500\n\n\nThere will also be a show match.",
            "$3,000",
        );
        let seen = groups
            .iter()
            .map(|group| {
                (
                    group.title.as_str(),
                    group.note.as_str(),
                    group.pictures[0].src.as_str(),
                    group.places.len(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            seen,
            [
                (
                    "Polar League",
                    "avatar for winning team",
                    "/desc-images/a.png",
                    2
                ),
                ("Snow League", "", "/desc-images/b.png", 1),
            ]
        );
        assert_eq!(notes, "There will also be a show match.");
    }
}
