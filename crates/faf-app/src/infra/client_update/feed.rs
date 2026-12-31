//! The release list without GitHub's API.
//!
//! The API answers an address sixty times an hour without an account, for
//! everybody behind that address together. A player whose address had used
//! them up was told of no release at all, a required one included, and went on
//! with a client the server no longer accepted. The repository's Atom feed and
//! its `releases/latest` page are part of the website and have no such limit.
//!
//! The feed names no installers and no checksums, and does not say which
//! release is a prerelease. [`release_list`] takes the last from the release
//! `releases/latest` leads to, and [`installer_name`] knows what the release
//! workflow calls each installer.

use faf_domain::state::{compare_versions, is_release_version, strip_version_prefix};
use serde_json::{json, Value};
use std::cmp::Ordering;

/// The feed's releases, shaped like the API's so that the same code reads
/// both, except that the notes are `body_html` and there are no assets.
///
/// `latest` is the tag of the newest full release. Anything newer is a
/// prerelease, and so is everything when there is no full release.
pub(super) fn release_list(feed: &str, latest: Option<&str>) -> Vec<Value> {
    feed.split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            let page = entry
                .split("href=\"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .find(|href| tag_in(href).is_some())?;
            let tag = tag_in(page)?;
            let pre_release = latest.is_none_or(|latest| {
                compare_versions(strip_version_prefix(tag), strip_version_prefix(latest))
                    == Ordering::Greater
            });
            Some(json!({
                "tag_name": tag,
                "html_url": page,
                "draft": false,
                "prerelease": pre_release,
                "published_at": element(entry, "updated").unwrap_or_default(),
                "body_html": unescape(element(entry, "content").unwrap_or_default()),
            }))
        })
        .collect()
}

/// The version tag a release page's address ends in.
pub(super) fn tag_in(page: &str) -> Option<&str> {
    let (_, tag) = page.split_once("/releases/tag/")?;
    is_release_version(tag).then_some(tag)
}

/// What the release workflow calls the installer that ends in `suffix`.
/// `None` for a kind it does not publish.
pub(super) fn installer_name(suffix: &str, version: &str) -> Option<String> {
    Some(match suffix {
        "-setup.exe" => format!("FAForever.Client_{version}_x64-setup.exe"),
        ".msi" => format!("FAForever.Client_{version}_x64_en-US.msi"),
        ".AppImage" => format!("FAForever.Client_{version}_amd64.AppImage"),
        ".deb" => format!("FAForever.Client_{version}_amd64.deb"),
        ".rpm" => format!("FAForever.Client-{version}-1.x86_64.rpm"),
        _ => return None,
    })
}

/// The text of the first `name` element, still escaped.
fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{name}"))?;
    let (_, rest) = rest.split_once('>')?;
    let (text, _) = rest.split_once(&format!("</{name}>"))?;
    Some(text)
}

/// Undo one level of escaping. `&amp;` goes last: the notes are HTML inside
/// XML, and an `&amp;lt;` is an escaped `<` in that HTML, not a tag.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Two releases the way github.com writes them.
    pub(crate) const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xml:lang="en-US">
  <link type="text/html" rel="alternate" href="https://github.com/Org/Repo/releases"/>
  <title>Release notes from Repo</title>
  <updated>2026-12-27T17:31:11Z</updated>
  <entry>
    <id>tag:github.com,2008:Repository/1/v1.3.0</id>
    <updated>2026-12-31T10:00:00Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/Org/Repo/releases/tag/v1.3.0"/>
    <title>FAForever Client v1.3.0</title>
    <content type="html">&lt;h3&gt;Features&lt;/h3&gt;
&lt;ul&gt;
&lt;li&gt;Shows &amp;lt;name&amp;gt; in the client&#39;s chat.&lt;/li&gt;
&lt;/ul&gt;</content>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1/v1.2.1</id>
    <updated>2026-12-27T18:09:45Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/Org/Repo/releases/tag/v1.2.1"/>
    <title>FAForever Client v1.2.1</title>
    <content type="html">&lt;p&gt;&lt;strong&gt;Required update.&lt;/strong&gt; Older versions of the client ask to install it right away.&lt;/p&gt;</content>
  </entry>
</feed>"#;

    #[test]
    fn the_feed_reads_like_the_api_s_release_list() {
        let releases = release_list(FEED, Some("v1.2.1"));
        assert_eq!(releases.len(), 2);
        assert_eq!(releases[0]["tag_name"], "v1.3.0");
        assert_eq!(
            releases[0]["prerelease"], true,
            "newer than the latest full release"
        );
        assert_eq!(
            releases[0]["body_html"],
            "<h3>Features</h3>\n<ul>\n<li>Shows &lt;name&gt; in the client's chat.</li>\n</ul>"
        );
        assert_eq!(releases[1]["tag_name"], "v1.2.1");
        assert_eq!(releases[1]["prerelease"], false);
        assert_eq!(releases[1]["published_at"], "2026-12-27T18:09:45Z");
        assert_eq!(
            releases[1]["html_url"],
            "https://github.com/Org/Repo/releases/tag/v1.2.1"
        );
    }

    #[test]
    fn without_a_full_release_every_release_is_a_prerelease() {
        assert!(release_list(FEED, None)
            .iter()
            .all(|release| release["prerelease"] == true));
    }

    #[test]
    fn a_page_that_is_not_the_feed_has_no_releases() {
        assert!(release_list("<html><body>Unicorn!</body></html>", None).is_empty());
        assert_eq!(tag_in("https://github.com/Org/Repo/releases"), None);
        assert_eq!(
            tag_in("https://github.com/Org/Repo/releases/tag/../../x"),
            None
        );
    }

    #[test]
    fn the_release_workflow_uses_the_installer_names_the_client_expects() {
        let workflow = include_str!("../../../../../.github/workflows/release.yml");
        for suffix in ["-setup.exe", ".msi"] {
            let name = installer_name(suffix, "${VERSION}").expect("published");
            assert!(workflow.contains(&name), "{name}");
        }
        for suffix in super::super::ASSET_SUFFIXES {
            if let Some(name) = installer_name(suffix, "1.2.1") {
                assert!(name.ends_with(suffix), "{name}");
            }
        }
    }
}
