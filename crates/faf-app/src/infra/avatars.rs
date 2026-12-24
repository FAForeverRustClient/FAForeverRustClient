//! The images of avatars as files in the client's cache, for the game's lobby.
//!
//! The interface shows an avatar straight from its address. The game can only
//! load a texture from a file.

use std::path::PathBuf;

/// Far above any avatar: they are 40 by 20 pixels.
const MAX_AVATAR_BYTES: usize = 1024 * 1024;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The image at `address`, downloaded once.
pub(super) async fn avatar_image(http: &reqwest::Client, address: &str) -> Result<PathBuf, String> {
    let (url, name) = image_of(address)?;
    let folder = super::cache_dir()?.join("avatars");
    let file = folder.join(name);
    if tokio::fs::try_exists(&file).await.unwrap_or(false) {
        return Ok(file);
    }
    let failed = |error: reqwest::Error| {
        let error = super::http::describe_transport_error(&error);
        format!("could not download the avatar: {error}")
    };
    let mut response = http
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(failed)?;
    let mut image = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        image.extend_from_slice(&chunk);
        if image.len() > MAX_AVATAR_BYTES {
            return Err("the avatar is implausibly large".into());
        }
    }
    if !image.starts_with(PNG_SIGNATURE) {
        return Err("the avatar is not a PNG".into());
    }
    let kept = async {
        tokio::fs::create_dir_all(&folder).await?;
        // Under its name only once it is whole: the game may look at any time.
        let part = folder.join(format!(".{:016x}", rand::random::<u64>()));
        tokio::fs::write(&part, &image).await?;
        tokio::fs::rename(&part, &file).await
    };
    kept.await
        .map_err(|error| format!("could not keep the avatar: {error}"))?;
    Ok(file)
}

/// Where to download an avatar, and the name of its file here. Older addresses
/// in FAF's database are `http`, which the content server has as `https` too.
fn image_of(address: &str) -> Result<(url::Url, String), String> {
    let mut url =
        url::Url::parse(address).map_err(|_| "the avatar's address is invalid".to_string())?;
    if url.scheme() == "http" {
        let _ = url.set_scheme("https");
    }
    if url.scheme() != "https" {
        return Err("the avatar's address is not a web address".into());
    }
    let name = url.path().rsplit('/').next().unwrap_or_default();
    let name: String = name
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => c,
            _ => '_',
        })
        .collect();
    if !name.to_ascii_lowercase().ends_with(".png") {
        return Err("the avatar is not a PNG".into());
    }
    Ok((url, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_avatar_is_kept_under_a_plain_file_name() {
        let (url, name) =
            image_of("http://content.faforever.com/faf/avatars/Lightning Bolt.png").unwrap();
        assert_eq!(
            url.as_str(),
            "https://content.faforever.com/faf/avatars/Lightning%20Bolt.png"
        );
        assert_eq!(name, "Lightning_20Bolt.png");
        for address in ["", "file:///C:/a.png", "https://x/..", "https://x/a.gif"] {
            assert!(image_of(address).is_err(), "{address}");
        }
    }
}
