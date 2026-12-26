//! Takes the people out of a recording before it leaves the client: a port of
//! `ui/src/dev/redact.ts`, whose lists of field names these are. A new kind of
//! personal field has to be added in both.
//!
//! - account names, clans and account ids become stand-ins, the same one for
//!   the same person throughout, so a bug that depends on who is who survives
//! - game ids change too: FAF's public API answers one with its players
//! - what somebody wrote becomes x's of the same shape
//! - tokens, passwords, addresses and sign-in links are removed
//! - e-mail and IP addresses, home folders and names inside other text go too

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::{Map, Value};

const REMOVED: &str = "[removed]";

const SECRET_KEYS: &[&str] = &[
    "token",
    "password",
    "secret",
    "apiKey",
    "signInLink",
    "verificationUri",
    "userCode",
    "ip",
    "publicAddress",
    "localCandidate",
    "remoteCandidate",
    "discord",
    "replayLink",
    "accountCreatedAt",
    "registeredAt",
];

const WRITTEN_KEYS: &[&str] = &[
    "content", "message", "text", "body", "note", "comment", "excerpt", "goal", "struggle",
    "markdown",
];

/// A string, or a list of strings, that names accounts wherever it appears.
const NAME_KEYS: &[&str] = &[
    "login",
    "logins",
    "username",
    "nickname",
    "sender",
    "user",
    "player",
    "playerName",
    "recorder",
    "uploader",
    "author",
    "fafName",
    "byName",
    "takenByName",
    "actorName",
    "decidedBy",
    "approvedBy",
    "by",
    "leader",
    "founder",
    "champion",
    "moderator",
    "oldName",
    "newName",
    "requestedLogin",
    "formerName",
    "matchedFormerName",
    "replayVaultPlayer",
    "channel",
    "activeChannel",
];

/// Lists of names under a key that means something else as a single value.
const NAME_LIST_KEYS: &[&str] = &[
    "friends",
    "foes",
    "staff",
    "mutedPlayers",
    "whitelistedHosts",
    "players",
    "teams",
    "autoJoinChannels",
    "serverAutoJoin",
];

const CLAN_KEYS: &[&str] = &["clan", "clanTag", "clanName"];
const ACCOUNT_ID_KEYS: &[&str] = &[
    "playerId",
    "player_id",
    "fafId",
    "authorId",
    "uploaderId",
    "ownerId",
    "actorFafId",
];
const GAME_ID_KEYS: &[&str] = &[
    "uid",
    "gameId",
    "replayId",
    "replayIds",
    "requestedGameId",
    "logGameId",
    "replayUid",
    "onlineLookupsOrder",
];

/// Objects whose keys are names, and whose keys are game ids.
const KEYED_BY_NAME: &[&str] = &["players", "readMarkers"];
const KEYED_BY_GAME: &[&str] = &["onlineLookups", "replayDetails"];

/// Wire words, which a player may well be called too.
const WORD_KEYS: &[&str] = &[
    "type",
    "kind",
    "status",
    "field",
    "mode",
    "state",
    "faction",
    "leaderboard",
    "ratingType",
    "modName",
    "technicalName",
    "queueName",
    "gameType",
    "visibility",
    "country",
    "elevation",
    "outcome",
    "theme",
    "activeTab",
    "tab",
    "section",
    "relation",
    "sort",
    "sortBy",
    "sound",
    "severity",
    "mapType",
    "adapter",
    "platform",
];

type Fields = Map<String, Value>;

/// Does this object's `name` belong to a person? Judged by what stands beside it.
fn names_account(object: &Fields) -> bool {
    [
        "roles",
        "elevation",
        "fafId",
        "playerId",
        "changeTime",
        "country",
        "defeated",
    ]
    .iter()
    .any(|key| object.contains_key(*key))
        || (object.contains_key("faction") && object.contains_key("rating"))
}

fn is_conversation(object: &Fields) -> bool {
    object.contains_key("messages") && object.contains_key("users")
}

fn is_game(object: &Fields) -> bool {
    object.contains_key("title") && object.contains_key("host")
}

fn is_account(object: &Fields) -> bool {
    object.contains_key("roles") || object.contains_key("login")
}

/// `teams` in a game is a list of names per team number: the numbers say
/// nothing, `teams` does.
fn inner_key<'a>(field: &'a str, inner: &Value, parent: &'a str) -> &'a str {
    if parent == "teams" && inner.is_array() {
        parent
    } else {
        field
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

static WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{L}\p{N}_\[\]-]{3,}"));
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"[A-Za-z0-9_.+-]+@[A-Za-z0-9_-]+\.[A-Za-z0-9_.-]+"));
static IPV4: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?-u:\b)[0-9]{1,3}(?:\.[0-9]{1,3}){3}(?-u:\b)"));
/// Anything an IPv6 address could be part of, checked whole by [`IPV6`]: the
/// `regex` crate has no look-around for the web pattern's edges.
static COLON_WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"[A-Za-z0-9_:]+"));
static IPV6: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)^(?:[0-9a-f]{1,4}:){3,7}[0-9a-f]{0,4}$"));
static HOME: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"((?:[A-Za-z]:)?[\\/]+(?:Users|home)[\\/]+)[^\\/]+"));
static JWT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*"));
static URL_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"(?i)([?&](?:token|code|state|key|secret|signature|access_token)=)[^&\s"]+"#)
});

#[derive(Default)]
struct Redactor {
    names: HashMap<String, String>,
    clans: HashMap<String, String>,
    accounts: HashMap<String, u64>,
    games: HashMap<String, u64>,
}

impl Redactor {
    /// First pass: learn every name, so the second finds them in text that
    /// came earlier.
    fn learn(&mut self, value: &Value, key: &str, owner: &Fields) {
        match value {
            Value::String(text) => {
                if is_name(key, text, owner) {
                    self.name(text);
                }
            }
            Value::Array(items) => {
                let names = NAME_LIST_KEYS.contains(&key) || NAME_KEYS.contains(&key);
                for item in items {
                    match item {
                        Value::String(text) if names => {
                            self.name(text);
                        }
                        _ => self.learn(item, if item.is_object() { "" } else { key }, owner),
                    }
                }
            }
            Value::Object(fields) => {
                for (field, inner) in fields {
                    if KEYED_BY_NAME.contains(&key) {
                        self.name(field);
                    }
                    self.learn(inner, inner_key(field, inner, key), fields);
                }
            }
            _ => {}
        }
    }

    fn redact(&mut self, value: &Value, key: &str, owner: &Fields) -> Value {
        match value {
            Value::String(text) => self.text(text, key, owner).into(),
            Value::Number(number) => match number.as_u64().filter(|number| *number > 0) {
                Some(number) => self.number(number, key, owner).into(),
                None => value.clone(),
            },
            Value::Array(items) => {
                let names = NAME_LIST_KEYS.contains(&key);
                items
                    .iter()
                    .map(|item| match item {
                        Value::String(text) if names => self.name(text).into(),
                        _ => self.redact(item, if item.is_object() { "" } else { key }, owner),
                    })
                    .collect()
            }
            Value::Object(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(field, inner)| {
                        (
                            self.field_name(field, key),
                            self.redact(inner, inner_key(field, inner, key), fields),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    fn name(&mut self, value: &str) -> String {
        // Channels are public rooms; a private conversation is named after a person.
        if value.is_empty() || value.starts_with('#') {
            return value.to_owned();
        }
        let next = self.names.len() + 1;
        self.names
            .entry(value.to_lowercase())
            .or_insert_with(|| format!("Player{next:03}"))
            .clone()
    }

    fn text(&mut self, value: &str, key: &str, owner: &Fields) -> String {
        if value.is_empty() {
            return String::new();
        }
        if SECRET_KEYS.contains(&key) {
            return REMOVED.into();
        }
        if is_name(key, value, owner) {
            return self.name(value);
        }
        if CLAN_KEYS.contains(&key) || (key == "tag" && owner.contains_key("members")) {
            let next = self.clans.len() + 1;
            return self
                .clans
                .entry(value.to_owned())
                .or_insert_with(|| format!("C{next}"))
                .clone();
        }
        if WRITTEN_KEYS.contains(&key) || (key == "topic" && is_conversation(owner)) {
            return value
                .chars()
                .map(|letter| {
                    if letter.is_alphanumeric() {
                        'x'
                    } else {
                        letter
                    }
                })
                .collect();
        }
        if ACCOUNT_ID_KEYS.contains(&key) && is_number(value) {
            return self.account(value).to_string();
        }
        if GAME_ID_KEYS.contains(&key) && is_number(value) {
            return self.game(value).to_string();
        }
        if WORD_KEYS.contains(&key) {
            return value.to_owned();
        }
        self.scrub(value)
    }

    fn number(&mut self, value: u64, key: &str, owner: &Fields) -> u64 {
        if ACCOUNT_ID_KEYS.contains(&key) || (key == "id" && is_account(owner)) {
            return self.account(&value.to_string());
        }
        if GAME_ID_KEYS.contains(&key) || (key == "id" && is_game(owner)) {
            return self.game(&value.to_string());
        }
        value
    }

    fn account(&mut self, id: &str) -> u64 {
        let next = 1_000_001 + self.accounts.len() as u64;
        *self.accounts.entry(id.to_owned()).or_insert(next)
    }

    fn game(&mut self, id: &str) -> u64 {
        let next = 9_000_001 + self.games.len() as u64;
        *self.games.entry(id.to_owned()).or_insert(next)
    }

    fn field_name(&mut self, field: &str, parent: &str) -> String {
        if KEYED_BY_NAME.contains(&parent) {
            return self.name(field);
        }
        if KEYED_BY_GAME.contains(&parent) && is_number(field) {
            return self.game(field).to_string();
        }
        if field.contains(|letter: char| letter.is_whitespace() || matches!(letter, '\\' | '/')) {
            return self.scrub(field);
        }
        field.to_owned()
    }

    fn scrub(&self, value: &str) -> String {
        let known = |word: &str| self.names.get(&word.to_lowercase());
        let text = JWT.replace_all(value, REMOVED);
        let text = URL_SECRET.replace_all(&text, format!("${{1}}{REMOVED}"));
        let text = EMAIL.replace_all(&text, REMOVED);
        let text = IPV4.replace_all(&text, REMOVED);
        let text = COLON_WORD.replace_all(&text, |found: &Captures| {
            if IPV6.is_match(&found[0]) {
                REMOVED.to_owned()
            } else {
                found[0].to_owned()
            }
        });
        let text = HOME.replace_all(&text, "${1}user");
        WORD.replace_all(&text, |found: &Captures| {
            let word = &found[0];
            if let Some(stand_in) = known(word) {
                return stand_in.clone();
            }
            word.split('-')
                .map(|part| match known(part) {
                    Some(stand_in) if part.chars().count() >= 3 => stand_in.as_str(),
                    _ => part,
                })
                .collect::<Vec<_>>()
                .join("-")
        })
        .into_owned()
    }
}

fn is_name(key: &str, value: &str, owner: &Fields) -> bool {
    match key {
        _ if NAME_KEYS.contains(&key) => true,
        "host" => is_game(owner),
        "from" | "to" => owner.contains_key("playerId"),
        "name" => names_account(owner) || (is_conversation(owner) && !value.starts_with('#')),
        _ => false,
    }
}

/// `value` without the people in it. Structure, and anything not personal, is
/// unchanged.
pub fn redacted(value: &Value) -> Value {
    let mut redactor = Redactor::default();
    let nobody = Fields::new();
    redactor.learn(value, "", &nobody);
    redactor.redact(value, "", &nobody)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_same_person_has_the_same_stand_in_whatever_came_first() {
        let out = redacted(&json!({
            "titled": { "subtitle": "Join Stormlord's game" },
            "games": [{ "id": 7, "title": "x", "host": "Stormlord", "teams": { "1": ["Stormlord", "Vex"] } }],
            "friends": ["stormlord"],
            "me": { "login": "Vex", "id": 12 },
        }));
        let stand_in = out["games"][0]["host"].as_str().unwrap();
        assert!(stand_in.starts_with("Player"));
        assert_eq!(out["friends"], json!([stand_in]));
        assert_eq!(out["games"][0]["teams"]["1"][0], stand_in);
        assert_eq!(out["games"][0]["teams"]["1"][1], out["me"]["login"]);
        assert_eq!(out["titled"]["subtitle"], format!("Join {stand_in}'s game"));
        assert_eq!(out["games"][0]["id"], 9_000_001);
        assert_eq!(out["me"]["id"], 1_000_001);
    }

    #[test]
    fn secrets_addresses_and_home_folders_go() {
        let out = redacted(&json!({
            "password": "hunter2",
            "signInLink": "https://example.com/x",
            "detail": "from 192.168.1.20, 2001:db8:0:1:1:1:1:1 and me@example.com in C:\\Users\\Someone\\maps",
            "url": "wss://example.com/?token=abc123&x=1",
            "content": "Hello there!",
            "time": "12:30:45",
        }));
        assert_eq!(
            out,
            json!({
                "password": "[removed]",
                "signInLink": "[removed]",
                "detail": "from [removed], [removed] and [removed] in C:\\Users\\user\\maps",
                "url": "wss://example.com/?token=[removed]&x=1",
                "content": "xxxxx xxxxx!",
                "time": "12:30:45",
            })
        );
    }

    #[test]
    fn wire_words_field_names_and_public_channels_stay() {
        let state = json!({
            "friends": ["global", "ready"],
            "channels": [{ "name": "#aeolus", "users": [], "messages": [] }],
            "rating": { "leaderboard": "global", "status": { "type": "ready" } },
            "teams": [{ "team": 1, "players": [{ "name": "Vex", "country": "de" }] }],
        });
        let out = redacted(&state);
        assert_eq!(out["rating"], state["rating"]);
        assert_eq!(out["channels"][0]["name"], "#aeolus");
        let player = out["teams"][0]["players"][0].as_object().unwrap();
        assert!(player.contains_key("name") && player.contains_key("country"));
        assert_ne!(player["name"], "Vex");
    }
}
