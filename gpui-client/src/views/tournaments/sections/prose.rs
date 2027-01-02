//! What organisers type, made readable. They write plain text with a blank line
//! here and there: bold lines for headings, one link a line, and pictures of any
//! size in the middle of it.

use super::*;

/// A picture taken out of a text, to be drawn at a size of our choosing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    pub src: String,
    pub href: Option<String>,
}

/// The text without its pictures, and the pictures. A picture that is a link
/// keeps its address.
pub(super) fn take_pictures(text: &str) -> (String, Vec<Picture>) {
    let mut out = String::with_capacity(text.len());
    let mut pictures = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let after = &rest[start + 2..];
        let found = after.find("](").and_then(|alt| {
            let address = &after[alt + 2..];
            let end = address.find(')')?;
            (!after[..alt + 2 + end].contains('\n')).then(|| (&address[..end], &address[end + 1..]))
        });
        let Some((address, mut tail)) = found else {
            out.push_str(&rest[..start + 2]);
            rest = after;
            continue;
        };
        let mut before = &rest[..start];
        let mut href = None;
        if let (Some(outer), Some(link)) = (before.strip_suffix('['), tail.strip_prefix("](")) {
            if let Some(end) = link.find(')') {
                href = Some(link[..end].to_owned());
                before = outer;
                tail = &link[end + 1..];
            }
        }
        out.push_str(before);
        if let Some(src) = address.split_whitespace().next() {
            pictures.push(Picture {
                src: src.to_owned(),
                href,
            });
        }
        rest = tail;
    }
    out.push_str(rest);
    (out, pictures)
}

/// The title a whole line in bold is meant as: `**Rules:**`.
pub(super) fn bold_line(line: &str) -> Option<&str> {
    let line = line.trim();
    let inner = line.strip_prefix("**")?;
    let inner = inner
        .strip_suffix("**")
        .or_else(|| inner.strip_suffix("**:"))?;
    let inner = inner.trim();
    (!inner.is_empty() && !inner.contains("**")).then_some(inner)
}

/// Markdown joins lines that follow each other into one paragraph. Organisers
/// mean the line breaks they typed, and a bold line that ends in a colon as a
/// heading, so both become what they were meant as.
pub(super) fn as_typed(text: &str) -> String {
    let lines = text.lines().collect::<Vec<_>>();
    let mut out = String::with_capacity(text.len() + lines.len() * 2);
    let mut code = false;
    for (index, line) in lines.iter().enumerate() {
        let fence = line.trim_start().starts_with("```");
        code ^= fence;
        let title = bold_line(line)
            .filter(|title| !code && (title.ends_with(':') || line.trim_end().ends_with(':')));
        if let Some(title) = title {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str("### ");
            out.push_str(title.trim_end_matches(':').trim_end());
            out.push_str("\n\n");
            continue;
        }
        out.push_str(line);
        let next = lines
            .get(index + 1)
            .is_some_and(|next| !next.trim().is_empty());
        if next && !code && !fence && !line.trim().is_empty() {
            out.push_str("  ");
        }
        out.push('\n');
    }
    out
}

/// A picture inside a box of `size`, whole and never larger. One that links
/// somewhere opens that.
pub(super) fn picture_box(
    id: impl Into<ElementId>,
    picture: &Picture,
    size: Size<Pixels>,
    base: &str,
) -> Option<Stateful<Div>> {
    let url = shared::https_url(&picture.src).or_else(|| shared::asset_url(base, &picture.src))?;
    let href = picture.href.as_deref().and_then(shared::https_url);
    Some(
        div()
            .id(id)
            .flex_none()
            .w(size.width)
            .max_w_full()
            .h(size.height)
            .relative()
            .overflow_hidden()
            .child(
                // Out of the flow, so the picture's own size cannot push the
                // box, or the card around it, wider.
                crate::http::pictures::img(SharedString::from(url))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .when_some(href, |frame, href| {
                frame
                    .cursor_pointer()
                    .on_click(move |_, _, cx| cx.open_url(&href))
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::{as_typed, take_pictures, Picture};

    #[test]
    fn pictures_leave_the_text_and_keep_their_link() {
        let (text, pictures) = take_pictures(
            "**By**\n![a](/desc-images/a.png) and [![b](https://x/b.png)](https://x) ![",
        );
        assert_eq!(text, "**By**\n and  ![");
        assert_eq!(
            pictures,
            [
                Picture {
                    src: "/desc-images/a.png".into(),
                    href: None
                },
                Picture {
                    src: "https://x/b.png".into(),
                    href: Some("https://x".into())
                },
            ]
        );
    }

    #[test]
    fn typed_line_breaks_and_bold_titles_survive() {
        assert_eq!(
            as_typed("Hello\n**Schedule:**\nDay 1\nDay 2\n\n**Write to a captain**"),
            "Hello  \n\n### Schedule\n\nDay 1  \nDay 2\n\n**Write to a captain**\n"
        );
        assert_eq!(as_typed("```\na\nb\n```"), "```\na\nb\n```\n");
    }
}
