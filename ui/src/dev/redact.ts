// Takes the people out of a recording before it leaves the client.
//
// - account names, clans and account ids become stand-ins, the same one for
//   the same person throughout, so a bug that depends on who is who survives
// - game ids change too: FAF's public API answers one with its players
// - what somebody wrote becomes x's of the same shape
// - tokens, passwords, addresses and sign-in links are removed
// - e-mail and IP addresses, home folders and names inside other text go too
//
// It works from field names, because a recording holds every slice of the
// state. A field this has never heard of is still searched for the names found
// elsewhere, but a new kind of personal field has to be added here.

type Fields = Record<string, unknown>;

const REMOVED = "[removed]";

const SECRET_KEYS = new Set([
  "token", "password", "secret", "apiKey", "signInLink", "verificationUri", "userCode", "ip", "publicAddress",
  "localCandidate", "remoteCandidate", "discord", "replayLink", "accountCreatedAt", "registeredAt",
]);

const WRITTEN_KEYS = new Set([
  "content", "message", "text", "body", "note", "comment", "excerpt", "goal", "struggle", "markdown",
]);

/** A string, or a list of strings, that names accounts wherever it appears. */
const NAME_KEYS = new Set([
  "login", "logins", "username", "nickname", "sender", "user", "player", "playerName", "recorder", "uploader", "author",
  "fafName", "byName", "takenByName", "actorName", "decidedBy", "approvedBy", "by", "leader", "founder", "champion",
  "moderator", "oldName", "newName", "requestedLogin", "formerName", "matchedFormerName", "replayVaultPlayer",
  "channel", "activeChannel",
]);

/** Lists of names under a key that means something else as a single value. */
const NAME_LIST_KEYS = new Set([
  "friends", "foes", "staff", "mutedPlayers", "whitelistedHosts", "players", "teams", "autoJoinChannels", "serverAutoJoin",
]);

const CLAN_KEYS = new Set(["clan", "clanTag", "clanName"]);
const ACCOUNT_ID_KEYS = new Set([
  "playerId", "player_id", "fafId", "authorId", "uploaderId", "ownerId", "actorFafId",
]);
const GAME_ID_KEYS = new Set(["uid", "gameId", "replayId", "replayIds", "requestedGameId", "logGameId", "replayUid", "onlineLookupsOrder"]);

/** Objects whose keys are names, and whose keys are game ids. */
const KEYED_BY_NAME = new Set(["players", "readMarkers"]);
const KEYED_BY_GAME = new Set(["onlineLookups", "replayDetails"]);

/** Wire words, which a player may well be called too. */
const WORD_KEYS = new Set([
  "type", "kind", "status", "field", "mode", "state", "faction", "leaderboard", "ratingType", "modName", "technicalName",
  "queueName", "gameType", "visibility", "country", "elevation", "outcome", "theme", "activeTab", "tab", "section",
  "relation", "sort", "sortBy", "sound", "severity", "mapType", "adapter", "platform",
]);

const isObject = (value: unknown): value is Fields => typeof value === "object" && value !== null && !Array.isArray(value);

/** Does this object's `name` belong to a person? Judged by what stands beside it. */
function namesAccount(object: Fields): boolean {
  return ["roles", "elevation", "fafId", "playerId", "changeTime", "country", "defeated"].some((key) => key in object)
    || ("faction" in object && "rating" in object);
}

const isConversation = (object: Fields): boolean => "messages" in object && "users" in object;
const isGame = (object: Fields): boolean => "title" in object && "host" in object;
/** `teams` in a game is a list of names per team number: the numbers say nothing, `teams` does. */
const innerKey = (field: string, inner: unknown, parent: string): string =>
  (parent === "teams" && Array.isArray(inner) ? parent : field);
const isAccount = (object: Fields): boolean => "roles" in object || "login" in object;

const WORD = /[\p{L}\p{N}_[\]-]{3,}/gu;
const EMAIL = /[\w.+-]+@[\w-]+\.[\w.-]+/g;
const IPV4 = /\b\d{1,3}(?:\.\d{1,3}){3}\b/g;
const IPV6 = /(?<![\w:])(?:[0-9a-f]{1,4}:){3,7}[0-9a-f]{0,4}(?![\w:])/gi;
const HOME = /((?:[A-Za-z]:)?[\\/]+(?:Users|home)[\\/]+)[^\\/]+/g;
const JWT = /eyJ[\w-]+\.[\w-]+\.[\w-]*/g;
const URL_SECRET = /([?&](?:token|code|state|key|secret|signature|access_token)=)[^&\s"]+/gi;

class Redactor {
  private names = new Map<string, string>();
  private clans = new Map<string, string>();
  private accounts = new Map<string, number>();
  private games = new Map<string, number>();

  /** First pass: learn every name, so the second finds them in text that came earlier. */
  learn(value: unknown, key = "", owner: Fields = {}): void {
    if (typeof value === "string") {
      if (this.isName(key, value, owner)) this.name(value);
    } else if (Array.isArray(value)) {
      const names = NAME_LIST_KEYS.has(key) || NAME_KEYS.has(key);
      for (const item of value) {
        if (names && typeof item === "string") this.name(item);
        else this.learn(item, isObject(item) ? "" : key, owner);
      }
    } else if (isObject(value)) {
      for (const [field, inner] of Object.entries(value)) {
        if (KEYED_BY_NAME.has(key)) this.name(field);
        this.learn(inner, innerKey(field, inner, key), value);
      }
    }
  }

  redact(value: unknown, key = "", owner: Fields = {}): unknown {
    if (typeof value === "string") return this.text(value, key, owner);
    if (typeof value === "number") return this.number(value, key, owner);
    if (Array.isArray(value)) {
      const names = NAME_LIST_KEYS.has(key);
      return value.map((item: unknown) =>
        (names && typeof item === "string" ? this.name(item) : this.redact(item, isObject(item) ? "" : key, owner)));
    }
    if (!isObject(value)) return value;
    return Object.fromEntries(Object.entries(value).map(([field, inner]) => [
      this.fieldName(field, key),
      this.redact(inner, innerKey(field, inner, key), value),
    ]));
  }

  private isName(key: string, value: string, owner: Fields): boolean {
    if (NAME_KEYS.has(key)) return true;
    if (key === "host") return isGame(owner);
    if (key === "from" || key === "to") return "playerId" in owner;
    return key === "name" && (namesAccount(owner) || (isConversation(owner) && !value.startsWith("#")));
  }

  private name(value: string): string {
    // Channels are public rooms; a private conversation is named after a person.
    if (value === "" || value.startsWith("#")) return value;
    const id = value.toLowerCase();
    let stand = this.names.get(id);
    if (stand === undefined) {
      stand = `Player${String(this.names.size + 1).padStart(3, "0")}`;
      this.names.set(id, stand);
    }
    return stand;
  }

  private text(value: string, key: string, owner: Fields): string {
    if (value === "") return value;
    if (SECRET_KEYS.has(key)) return REMOVED;
    if (this.isName(key, value, owner)) return this.name(value);
    if (CLAN_KEYS.has(key) || (key === "tag" && "members" in owner)) return stand(this.clans, value, (index) => `C${index}`);
    if (WRITTEN_KEYS.has(key) || (key === "topic" && isConversation(owner))) return value.replace(/[\p{L}\p{N}]/gu, "x");
    if (ACCOUNT_ID_KEYS.has(key) && /^\d+$/.test(value)) return String(this.account(value));
    if (GAME_ID_KEYS.has(key) && /^\d+$/.test(value)) return String(this.game(value));
    return WORD_KEYS.has(key) ? value : this.scrub(value);
  }

  private number(value: number, key: string, owner: Fields): number {
    if (value <= 0) return value;
    if (ACCOUNT_ID_KEYS.has(key) || (key === "id" && isAccount(owner))) return this.account(String(value));
    if (GAME_ID_KEYS.has(key) || (key === "id" && isGame(owner))) return this.game(String(value));
    return value;
  }

  private account(id: string): number {
    return stand(this.accounts, id, (index) => 1_000_000 + index);
  }

  private game(id: string): number {
    return stand(this.games, id, (index) => 9_000_000 + index);
  }

  private fieldName(field: string, parent: string): string {
    if (KEYED_BY_NAME.has(parent)) return this.name(field);
    if (KEYED_BY_GAME.has(parent) && /^\d+$/.test(field)) return String(this.game(field));
    return /[\s\\/]/.test(field) ? this.scrub(field) : field;
  }

  private scrub(value: string): string {
    const known = (word: string) => this.names.get(word.toLowerCase());
    return value
      .replace(JWT, REMOVED)
      .replace(URL_SECRET, `$1${REMOVED}`)
      .replace(EMAIL, REMOVED)
      .replace(IPV4, REMOVED)
      .replace(IPV6, REMOVED)
      .replace(HOME, "$1user")
      .replace(WORD, (word) => known(word) ?? word.split("-").map((part) => (part.length >= 3 ? known(part) ?? part : part)).join("-"));
  }
}

function stand<T>(known: Map<string, T>, value: string, make: (index: number) => T): T {
  let result = known.get(value);
  if (result === undefined) {
    result = make(known.size + 1);
    known.set(value, result);
  }
  return result;
}

/** `value` without the people in it. Structure, and anything not personal, is unchanged. */
export function redacted<T>(value: T): T {
  const redactor = new Redactor();
  redactor.learn(value);
  return redactor.redact(value) as T;
}
