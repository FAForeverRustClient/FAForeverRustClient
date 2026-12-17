//! The news hub's posts, read from the files the website's own news hub page
//! reads (`/data/newshub.json` and `/data/tournament-news.json` on
//! www.faforever.com), so the tab shows the same stories in the same order.
//!
//! The posts carry HTML a person wrote. It is reduced to plain text with the
//! core's `to_plain_text` before anything is drawn, and only `https://`
//! addresses are kept for links and pictures.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use faf_domain::protocol::markup::{first_link_url, to_plain_text};
use gpui_kit::http_client::{AsyncBody, HttpClient, Inner, Request};
use serde_json::Value;

use crate::datetime;
use crate::http::Unqueued;

/// The page the tab stands in for, opened by "Open in browser".
pub const NEWS_HUB_URL: &str = "https://www.faforever.com/newshub";
/// The posts, featured story first.
const POSTS_URL: &str = "https://www.faforever.com/data/newshub.json";
/// The boxes under the stories: news requests, community game night.
const COMMUNITY_URL: &str = "https://www.faforever.com/data/tournament-news.json";

/// One story.
#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub title: String,
    pub text: String,
    /// The day it was posted, written for the client language; empty when
    /// the post has no readable date.
    pub date: String,
    /// Where the story leads (a tournament, a forum thread, the post).
    pub link: Option<String>,
    pub picture: Option<String>,
}

/// One of the boxes under the stories.
#[derive(Debug, Clone, PartialEq)]
pub struct Invitation {
    pub title: String,
    pub text: String,
    pub link: String,
}

/// What the news hub holds right now.
#[derive(Debug, Clone, PartialEq)]
pub struct Feed {
    pub updated: std::time::SystemTime,
    pub cached: bool,
    pub posts: Vec<Post>,
    pub invitations: Vec<Invitation>,
}

/// Fetch both files. The stories are the tab; the boxes under them are a
/// bonus, so a failure there leaves them out rather than failing the tab.
pub async fn fetch(client: Arc<dyn HttpClient>) -> anyhow::Result<Feed> {
    let dir = stored_dir();
    let stories = async {
        let body = get(&client, POSTS_URL).await?;
        let posts = parse_posts(&body)?;
        if let Some(dir) = &dir {
            store_in(dir, POSTS_FILE, &body);
        }
        Ok::<_, anyhow::Error>(posts)
    };
    let community = async {
        Ok::<_, anyhow::Error>(match get(&client, COMMUNITY_URL).await {
            Ok(body) => {
                if let Some(dir) = &dir {
                    store_in(dir, COMMUNITY_FILE, &body);
                }
                parse_invitations(&body)
            }
            Err(_) => Vec::new(),
        })
    };
    // A story failure still returns immediately. The optional file cannot
    // fail the tab or make a failed story request wait for its timeout.
    let (posts, invitations) = tokio::try_join!(stories, community)?;
    Ok(Feed {
        posts,
        invitations,
        updated: std::time::SystemTime::now(),
        cached: false,
    })
}

/// The files as last fetched, kept under the client cache so the tab opens
/// with the stories it showed last time while it asks for new ones. They are
/// the website's public files, stored as they came and parsed again on read,
/// so dates follow the language chosen now.
const POSTS_FILE: &str = "newshub.json";
const COMMUNITY_FILE: &str = "tournament-news.json";
/// Far above the real files (tens of kilobytes); a larger answer is not kept.
const MAX_STORED_BYTES: usize = 4 * 1024 * 1024;

fn stored_dir() -> Option<PathBuf> {
    faf_app::infra::cache_dir()
        .ok()
        .map(|root| root.join("gpui-news"))
}

pub(crate) fn inspect_cache(clear: bool) -> Option<(u64, usize)> {
    inspect_in(&stored_dir()?, clear).ok()
}

fn inspect_in(dir: &Path, clear: bool) -> std::io::Result<(u64, usize)> {
    let mut usage = (0, 0);
    for name in [POSTS_FILE, COMMUNITY_FILE] {
        let path = dir.join(name);
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            result => result?,
        };
        if !meta.is_file() {
            continue;
        }
        if clear {
            std::fs::remove_file(path)?;
        } else {
            usage.0 += meta.len();
            usage.1 += 1;
        }
    }
    Ok(usage)
}

/// The feed from the last fetch, or `None` when there is none to show.
/// Reads files: call it off the UI thread.
pub fn stored() -> Option<Feed> {
    stored_in(&stored_dir()?)
}

fn stored_in(dir: &Path) -> Option<Feed> {
    let posts = parse_posts(&std::fs::read(dir.join(POSTS_FILE)).ok()?).ok()?;
    if posts.is_empty() {
        return None;
    }
    let invitations = std::fs::read(dir.join(COMMUNITY_FILE))
        .map(|body| parse_invitations(&body))
        .unwrap_or_default();
    let updated = dir.join(POSTS_FILE).metadata().ok()?.modified().ok()?;
    Some(Feed {
        posts,
        invitations,
        updated,
        cached: true,
    })
}

/// Best effort: a file that cannot be written is fetched again next time.
/// Written beside and then moved over the old one, so a reader never sees
/// half a file.
fn store_in(dir: &Path, name: &str, body: &[u8]) {
    if body.len() > MAX_STORED_BYTES {
        return;
    }
    let temporary = dir.join(format!("{name}.part"));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&temporary, body))
        .and_then(|()| std::fs::rename(&temporary, dir.join(name)));
    if let Err(error) = written {
        tracing::debug!(kind = ?error.kind(), "news hub file not kept");
        let _ = std::fs::remove_file(&temporary);
    }
}

/// The body of an `https` GET, through the client GPUI loads pictures with
/// (`crate::http`), which holds the whole body in memory under its size cap.
/// Marked [`Unqueued`] so a backlog of pictures never delays the feed.
async fn get(client: &Arc<dyn HttpClient>, url: &str) -> anyhow::Result<Vec<u8>> {
    let request = Request::get(url)
        .extension(Unqueued)
        .body(AsyncBody::empty())?;
    let response = client.send(request).await?;
    if !response.status().is_success() {
        anyhow::bail!("{url} answered {}", response.status());
    }
    match response.into_body().0 {
        Inner::Bytes(body) => Ok(body.into_inner().to_vec()),
        Inner::Empty => Ok(Vec::new()),
        Inner::AsyncReader(_) => anyhow::bail!("{url} answered with a stream"),
    }
}

/// An `https://` address from a JSON field, or `None`.
fn https(value: Option<&Value>) -> Option<String> {
    let url = value?.as_str()?.trim();
    (url.starts_with("https://") && !url.contains(['<', '>', '"', ' '])).then(|| url.to_owned())
}

/// The stories in `newshub.json`, in the order the file gives them (the
/// news hub's own: the featured story first). An entry without a title is
/// skipped; a file that is not a list of entries is an error.
pub fn parse_posts(body: &[u8]) -> anyhow::Result<Vec<Post>> {
    let Value::Array(entries) = serde_json::from_slice(body)? else {
        anyhow::bail!("the news hub file is not a list");
    };
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let title = to_plain_text(entry.get("title")?.as_str()?);
            if title.is_empty() {
                return None;
            }
            let text = entry
                .get("content")
                .and_then(Value::as_str)
                .map(to_plain_text)
                .unwrap_or_default();
            // WordPress writes the site's local time without a zone, so only
            // the day is shown, unshifted.
            let date = entry
                .get("date")
                .and_then(Value::as_str)
                .and_then(|date| date.get(..10))
                .map(|day| datetime::short_date_of(day, ""))
                .unwrap_or_default();
            Some(Post {
                title,
                text,
                date,
                link: https(entry.get("link")),
                picture: https(entry.get("media")),
            })
        })
        .collect())
}

/// The boxes in `tournament-news.json`: each entry's `content` is HTML with
/// one link per box, its first paragraph the heading and the rest the text.
/// Anything that does not read that way is left out.
pub fn parse_invitations(body: &[u8]) -> Vec<Invitation> {
    let Ok(Value::Array(entries)) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| entry.get("content")?.as_str())
        .flat_map(invitations_in)
        .collect()
}

fn invitations_in(html: &str) -> Vec<Invitation> {
    let mut found = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<a ") {
        let anchor = &rest[start..];
        let end = anchor.find("</a>").unwrap_or(anchor.len());
        let (whole, after) = anchor.split_at(end);
        rest = after;
        let link = first_link_url(whole);
        let Some(open) = whole.find('>') else {
            continue;
        };
        let mut paragraphs = whole[open + 1..]
            .split("</p>")
            .map(to_plain_text)
            .filter(|text| !text.is_empty());
        let Some(title) = paragraphs.next() else {
            continue;
        };
        let text = paragraphs.collect::<Vec<_>>().join(" ");
        if !link.is_empty() {
            found.push(Invitation { title, text, link });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_stories_in_the_hubs_order_as_plain_text() {
        let body = br#"[
            {"title":"Cup &#8211; 2v2","content":"<p>Sign up by <b>Friday</b>.</p>",
             "date":"2026-11-16T09:53:41","link":"https://tournaments.example/t/1",
             "media":"https://site.example/cup.jpg","sortIndex":"1000"},
            {"title":"Second","content":"","date":"not a date",
             "link":"http://plain.example/","media":""},
            {"title":"","content":"<p>No title</p>"}
        ]"#;
        let posts = parse_posts(body).unwrap();
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].title, "Cup \u{2013} 2v2");
        assert_eq!(posts[0].text, "Sign up by Friday.");
        assert!(!posts[0].date.is_empty());
        assert_eq!(
            posts[0].link.as_deref(),
            Some("https://tournaments.example/t/1")
        );
        assert_eq!(
            posts[0].picture.as_deref(),
            Some("https://site.example/cup.jpg")
        );
        assert_eq!(posts[1].title, "Second");
        assert_eq!(posts[1].date, "");
        assert_eq!(posts[1].link, None, "only https links are opened");
        assert_eq!(posts[1].picture, None);
    }

    #[test]
    fn news_clear_keeps_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        store_in(dir, POSTS_FILE, b"[]");
        store_in(dir, COMMUNITY_FILE, b"[]");
        std::fs::write(dir.join("notes"), b"keep").unwrap();
        assert_eq!(inspect_in(dir, false).unwrap(), (4, 2));
        inspect_in(dir, true).unwrap();
        assert_eq!(inspect_in(dir, false).unwrap(), (0, 0));
        assert!(dir.join("notes").exists());
    }

    #[test]
    fn the_last_fetched_files_come_back_as_the_feed() {
        let dir = tempfile::tempdir().expect("test folder");
        let dir = dir.path().join("gpui-news");
        assert_eq!(stored_in(&dir), None, "nothing stored yet");

        store_in(
            &dir,
            POSTS_FILE,
            br#"[{"title":"Cup","content":"<p>Sign up</p>","date":"2026-11-16T09:53:41"}]"#,
        );
        let feed = stored_in(&dir).expect("stored stories");
        assert_eq!(feed.posts.len(), 1);
        assert_eq!(feed.posts[0].title, "Cup");
        assert!(feed.invitations.is_empty(), "the boxes are optional");

        store_in(
            &dir,
            COMMUNITY_FILE,
            br#"[{"content":"<a href=\"https://chat.example/requests\"><p>Planning an event?</p></a>"}]"#,
        );
        assert_eq!(stored_in(&dir).expect("stored feed").invitations.len(), 1);

        // A newer fetch replaces the file; no partial file is left beside it.
        store_in(&dir, POSTS_FILE, br#"[{"title":"Night","content":""}]"#);
        assert_eq!(stored_in(&dir).expect("replaced").posts[0].title, "Night");
        assert!(!dir.join(format!("{POSTS_FILE}.part")).exists());

        // A broken or empty file shows nothing rather than an empty tab.
        store_in(&dir, POSTS_FILE, b"[]");
        assert_eq!(stored_in(&dir), None);
        store_in(&dir, POSTS_FILE, b"<html>");
        assert_eq!(stored_in(&dir), None);
    }

    #[test]
    fn a_file_that_is_not_a_list_is_an_error() {
        assert!(parse_posts(b"{}").is_err());
        assert!(parse_posts(b"<html>").is_err());
        assert_eq!(parse_posts(b"[]").unwrap(), Vec::new());
    }

    #[test]
    fn reads_one_box_per_link_with_its_heading_and_text() {
        let body = br#"[{"content":"\n<a class=\"column6\" href=\"https://chat.example/requests\" rel=\"noopener\">\n<p>Planning an event?</p>\n<p>Ask for a news post.</p>\n<p>It shows up here.</p>\n</a>\n<a href=\"https://forum.example/night\"><p>Game night</p><p>Every other week.</p></a>\n<a href=\"javascript:alert(1)\"><p>Bad</p></a>\n<p class=\"wp-block-paragraph\"></p>\n","category":[638]}]"#;
        let found = parse_invitations(body);
        assert_eq!(
            found,
            vec![
                Invitation {
                    title: "Planning an event?".into(),
                    text: "Ask for a news post. It shows up here.".into(),
                    link: "https://chat.example/requests".into(),
                },
                Invitation {
                    title: "Game night".into(),
                    text: "Every other week.".into(),
                    link: "https://forum.example/night".into(),
                },
            ]
        );
        assert!(parse_invitations(b"nonsense").is_empty());
    }
}
