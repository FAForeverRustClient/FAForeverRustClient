use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use faf_domain::state::{InstalledMod, VaultMod};
use gpui_kit::http_client::Url;

#[derive(Clone)]
pub(super) struct ModRow {
    pub vault: Option<VaultMod>,
    pub installed: Option<InstalledMod>,
    pub thumbnail_url: Option<String>,
}

impl ModRow {
    pub fn new(vault: Option<VaultMod>, installed: Option<InstalledMod>) -> Self {
        let thumbnail_url = vault
            .as_ref()
            .and_then(|record| sanitize_thumbnail_url(&record.thumbnail_url));
        Self {
            vault,
            installed,
            thumbnail_url,
        }
    }

    pub fn has_update(&self) -> bool {
        self.installed
            .as_ref()
            .zip(self.vault.as_ref())
            .is_some_and(|(installed, vault)| newer_version(&installed.version, &vault.version))
    }
}

pub(super) fn sanitize_thumbnail_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut url = Url::parse(trimmed).ok()?;
    if url.scheme() == "http" {
        url.set_scheme("https").ok()?;
    }
    (url.scheme() == "https").then(|| url.to_string())
}

#[derive(Default)]
struct OwnedIndex {
    /// Hash of every item's uid, name and author. The slice's address is no
    /// key: the list can change in place, or a new one can take the memory
    /// of an old one, and stale positions would point at the wrong mod.
    fingerprint: Option<u64>,
    uids: HashMap<String, usize>,
    identities: HashMap<(String, String), Option<usize>>,
}

impl OwnedIndex {
    fn sync<T>(&mut self, items: &[T], fields: impl Fn(&T) -> (&str, &str, &str)) {
        let len = items.len();
        let mut hasher = DefaultHasher::new();
        len.hash(&mut hasher);
        for item in items {
            fields(item).hash(&mut hasher);
        }
        let fingerprint = Some(hasher.finish());
        if self.fingerprint == fingerprint {
            return;
        }
        self.fingerprint = fingerprint;
        self.uids.clear();
        self.identities.clear();
        self.uids.reserve(len);
        self.identities.reserve(len);
        for (ix, item) in items.iter().enumerate() {
            let (uid, name, author) = fields(item);
            self.uids.insert(uid.to_owned(), ix);
            self.identities
                .entry(identity(name, author))
                .and_modify(|entry| *entry = None)
                .or_insert(Some(ix));
        }
    }

    fn by_identity(&self, key: &(String, String)) -> Option<usize> {
        self.identities.get(key).copied().flatten()
    }
}

/// Cached counterpart index across `mods.vault` and `mods.installed`.
/// Rebuilt only when a list's uids, names or authors change.
#[derive(Default)]
pub(super) struct CounterpartCache {
    vault: OwnedIndex,
    installed: OwnedIndex,
}

impl CounterpartCache {
    pub fn sync(&mut self, vault: &[VaultMod], installed: &[InstalledMod]) {
        self.vault
            .sync(vault, |item| (&item.uid, &item.display_name, &item.author));
        self.installed.sync(installed, |item| {
            (&item.uid, &item.display_name, &item.author)
        });
    }

    pub fn installed_for<'a>(
        &self,
        record: &VaultMod,
        vault: &[VaultMod],
        installed: &'a [InstalledMod],
    ) -> Option<&'a InstalledMod> {
        self.installed
            .uids
            .get(record.uid.as_str())
            .and_then(|&ix| installed.get(ix))
            .or_else(|| {
                let key = identity(&record.display_name, &record.author);
                let latest = self.vault.by_identity(&key).and_then(|ix| vault.get(ix))?;
                (latest.mod_id == record.mod_id && latest.uid == record.uid)
                    .then(|| {
                        self.installed
                            .by_identity(&key)
                            .and_then(|ix| installed.get(ix))
                    })
                    .flatten()
            })
    }

    pub fn vault_for<'a>(
        &self,
        record: &InstalledMod,
        vault: &'a [VaultMod],
    ) -> Option<&'a VaultMod> {
        self.vault
            .uids
            .get(record.uid.as_str())
            .and_then(|&ix| vault.get(ix))
            .or_else(|| {
                let key = identity(&record.display_name, &record.author);
                self.installed.by_identity(&key)?;
                self.vault.by_identity(&key).and_then(|ix| vault.get(ix))
            })
    }
}

fn identity(name: &str, author: &str) -> (String, String) {
    (name.trim().to_lowercase(), author.trim().to_lowercase())
}

pub(super) fn newer_version(installed: &str, vault: &str) -> bool {
    let (installed, vault) = (installed.trim(), vault.trim());
    if installed.is_empty() || vault.is_empty() {
        return false;
    }
    if let (Ok(installed), Ok(vault)) = (installed.parse::<f64>(), vault.parse::<f64>()) {
        if installed.is_finite() && vault.is_finite() {
            return vault > installed;
        }
    }
    natural_order(&vault.to_lowercase(), &installed.to_lowercase()).is_gt()
}

fn natural_order(mut left: &str, mut right: &str) -> Ordering {
    while let (Some(a), Some(b)) = (left.chars().next(), right.chars().next()) {
        if a.is_ascii_digit() && b.is_ascii_digit() {
            let prefix = |value: &str| value.bytes().take_while(u8::is_ascii_digit).count();
            let (a, rest_a) = left.split_at(prefix(left));
            let (b, rest_b) = right.split_at(prefix(right));
            let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
            let order = a.len().cmp(&b.len()).then_with(|| a.cmp(b));
            if !order.is_eq() {
                return order;
            }
            (left, right) = (rest_a, rest_b);
        } else {
            let order = a.cmp(&b);
            if !order.is_eq() {
                return order;
            }
            (left, right) = (&left[a.len_utf8()..], &right[b.len_utf8()..]);
        }
    }
    left.is_empty().cmp(&right.is_empty()).reverse()
}

pub(super) fn clean_description(value: &str) -> &str {
    let mut value = value.trim();
    if value
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("<loc"))
    {
        if let Some((_, description)) = value.split_once('>') {
            value = description.trim_start();
        }
    }
    if let Some(rest) = value.strip_prefix('[') {
        if let Some(rest) = rest.trim_start_matches('=').strip_prefix('[') {
            value = rest;
        }
    }
    if let Some(rest) = value.strip_suffix(']') {
        if let Some(rest) = rest.trim_end_matches('=').strip_suffix(']') {
            value = rest;
        }
    }
    value.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_updates_require_a_newer_known_version() {
        assert!(!newer_version("3.0", "3"));
        assert!(!newer_version("1.9", "1.10"));
        assert!(!newer_version("", "3"));
        assert!(!newer_version("v1.10", "v1.9"));
        assert!(newer_version("v1.9", "v1.10"));
        assert!(newer_version("2", "3"));
    }
}
