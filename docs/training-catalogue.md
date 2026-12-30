# The training catalogue: repository layout and manifest format

The Training tab reads its library from a JSON manifest at
`FAF_TRAINING_CATALOGUE_URL`. This is the contract for that document, so the
catalogue can be created and maintained without touching the client.

Nothing here is a client release. Adding a guide, retagging one, adding a
trainer or changing the training Discord invite is a commit in the catalogue
repository and reaches every client on its next load.

---

## Why a Git repository

The alternatives, and why this one:

- **In the client** (a JSON file in the crate): every guide change would need a
  client release. It is also the mistake of putting content in the client that
  belongs behind an API.
- **A service**: the right answer the day submissions need to be written from
  inside the client by people without a GitHub account. Until then it is a
  server to write, host, deploy and secure for content that is text.
- **The FAF API**: `tutorial` and `tutorialCategory` already exist, so tags
  could be added there. That is a schema change to the central database, an API
  change and an admin UI change, and it needs the API team's agreement. Guides
  are prose, not relational data.
- **A Git repository**: no service, no auth to read, CDN-fast, versioned and
  cacheable offline, with the commit log as the audit trail and the
  collaborator list as the trainer list. A link is submitted as an *issue*,
  and accepting it commits the entry straight to `main`. A guide written in
  the client is a *pull request*, because it is a file and may carry
  pictures, and an issue can hold neither: accepting merges exactly the
  commit the trainer read, then adds the entry the same way.

The repository is `FAForeverRustClient/guides`.

The client already reads a published document from GitHub this way: the
changelog comes from `faforever.github.io/fa/changelog` plus
`raw.githubusercontent.com`, deliberately off GitHub's rate-limited API.

---

## Repository layout

```
guides/                           FAForeverRustClient/guides
├─ README.md                      how to add a guide, for people who will
├─ catalogue.json                 THE manifest the client fetches
├─ guides/
│  ├─ setons-t1-build-order.md    long-form guides, one file each
│  ├─ economy-fundamentals.md
│  └─ images/
│     └─ setons-t1-build-order/   a guide's pictures, in a folder named after it
├─ lessons/
│  ├─ README.md                   how to write a lesson
│  └─ FAF_Lesson_Gunships_01/     a playable lesson: one scripted map folder each
└─ .github/
   ├─ validate.mjs                the checks, also run by the workflow
   ├─ ISSUE_TEMPLATE/
   │  └─ training-submission.yml  the form a submission by hand is filled in on
   └─ workflows/
      └─ validate.yml             fail a PR whose manifest does not parse
```

`catalogue.json` is the only file the client reads on its own. Guides under
`guides/` are linked from it by their raw URL, which is what makes them editable
as Markdown rather than as strings inside JSON. A lesson's files are downloaded
when a player starts it.

Serve the manifest from
`https://raw.githubusercontent.com/FAForeverRustClient/guides/main/catalogue.json`,
which is what `FAF_TRAINING_CATALOGUE_URL` should be set to.

**Name the branch, do not write `HEAD`.** This document said `HEAD` at first,
on the reasoning that it survives a rename of the default branch. It does, and
it also serves stale content: `raw.githubusercontent.com` caches its resolution
of `HEAD` separately from the file, and no query parameter bypasses that, so a
`HEAD` URL kept answering with the document from before the last commit. `main`
answers with what the branch points at. Both this and GitHub Pages are CDN
served, and neither is rate limited the way the API is.

### The validation workflow earns its place

A manifest is hand-edited, and the client is deliberately forgiving: an entry
with a typo in a field name loses that field silently rather than sinking the
document. That forgiveness is right at runtime and wrong when a change is going in, which
is what `validate.yml` is for. Minimum: the document parses, every `id` is
unique, every `related` id resolves, and every `url` is `https://`.

---

## `catalogue.json`

Everything is optional. The client fills in what a document does not state and
ignores fields it does not know, so this format can gain a field without
breaking older clients, and an older manifest keeps working against a newer
client.

```json
{
  "links": {
    "discordUrl": "https://discord.gg/By9tNUAq8B",
    "replayReviewChannel": "https://discord.com/channels/123.../456...",
    "replayReviewUrl": "https://forum.faforever.com/category/4/i-need-help",
    "replayReviewCategory": 4,
    "contributeUrl": "https://forum.faforever.com/category/4/i-need-help",
    "contributeCategory": 4,
    "wikiUrl": "https://wiki.faforever.com"
  },
  "trainers": [
    {
      "name": "Seraphim-Noob",
      "fafId": 101,
      "role": "Personal trainer",
      "topics": ["economy", "buildOrder"],
      "gameModes": ["1v1", "2v2"],
      "ratingMin": 1000,
      "ratingMax": 1800,
      "languages": ["English", "Deutsch"],
      "discord": "seraphimnoob",
      "note": "Happy to look at ladder games.",
      "accepting": true
    }
  ],
  "resources": [
    {
      "id": "setons-t1-build-order",
      "title": "Seton's Clutch T1 build order",
      "summary": "Four mexes, then land. What to do differently in the middle.",
      "kind": "buildOrder",
      "level": "beginner",
      "url": "https://raw.githubusercontent.com/FAForeverRustClient/guides/main/guides/setons-t1-build-order.md",
      "author": "Someone",
      "ratingMin": 700,
      "ratingMax": 1200,
      "gameModes": ["4v4"],
      "topics": ["buildOrder", "economy"],
      "maps": ["Setons Clutch"],
      "factions": ["uef"],
      "durationMinutes": 8,
      "related": ["economy-fundamentals"],
      "approvedBy": "A trainer",
      "updatedAt": "2026-09-04"
    }
  ]
}
```

### `links`

| Field | Meaning |
| --- | --- |
| `discordUrl` | The invite to FAF's Discord, which is the whole community server and not a training room; the button says so. An empty value hides the hero's Discord button rather than sending anyone to a guess. |
| `replayReviewChannel` | The channel a replay review is asked in, as a `https://discord.com/channels/<guild>/<channel>` address. Discord's desktop application follows one straight there, and the client copies the request on the way, so the player lands in the right place with one paste left to do. Turn on Developer Mode in Discord and use *Copy Link* on the channel. Empty falls back to the invite. |
| `replayReviewUrl` | Read but not shown. It named the forum's "I need help" category, which has nothing to do with replay reviews: those are asked for and answered in the Discord review channel and nowhere else, so the hero's "past reviews" button opens `replayReviewChannel`. |
| `replayReviewCategory` | That category as a NodeBB id. Only used for the forum link; a request needs neither. |
| `contributeUrl` / `contributeCategory` | The forum fallback for submissions, used only by a build with no catalogue repository configured. Otherwise a submission is an issue. |
| `wikiUrl` | The wiki's entry point. |

A manifest that omits any of these inherits the value shipped with the client,
so adding resources does not mean restating the destinations.

### `trainers`

Only `name` is required. `accepting` defaults to `true`: a trainer listed at
all is presumed to be coaching, and stepping back is the thing worth writing
down. A paused trainer stays on screen and is marked, because "this person
coaches, just not right now" is more useful than a name that vanished.

`fafId` is the field worth chasing. With it the tile stops being a string: the
player card opens, the real rating and avatar resolve, and the trainer can be
messaged from inside the client. It is the same reason a tournament entrant
carries one.

### `resources`

`id` and `title` are required; an entry missing either is dropped, because the
id is what `related` and the recommendation list address it by and a nameless
row is not something a reader can act on.

| Field | Values |
| --- | --- |
| `kind` | `video`, `guide`, `buildOrder`, `replayAnalysis`, `lesson`, `community`. Defaults to `guide`. |
| `level` | `beginner`, `intermediate`, `advanced`, or absent. |
| `topics` | `economy`, `buildOrder`, `micro`, `strategy`, `armyComposition`, `mapControl`, `scouting`, `factions`, `teamplay`, `interface`. A closed set on purpose: free tags produce forty near-synonyms nobody can filter by. |
| `gameModes` | The matchmaker queues (`1v1`, `2v2`, `3v3`, `4v4`), plus `Seton's Clutch` as a tag of its own: see below. Free text, so a mod's own queue works too, and the filter offers whatever the catalogue contains. |
| `maps` | Map names as a player reads them. Matched case-insensitively and by substring, so `Setons Clutch`, `SCMP_009` and "Seton's" find each other. |
| `imageUrl` | The picture the entry's tile and page lead with. For a build order, the exact preview of the vault folder its replays were recorded on, `https://content.faforever.com/maps/previews/large/<folder>.png`: a map name alone can resolve to the wrong folder (two vault maps are called Seton's Clutch, and the one the name finds is a remake). Read the folder off a replay's header, `mapname`. Leave it out on a video: the still is derived from the address. For a channel, its own channel picture (the `og:image` of the channel page): the library shows creators as round avatars, the way the platforms do. |
| `ratingMin` / `ratingMax` | Either may be absent, and an absent bound is open. Stated numbers win over the band a `level` implies. |
| `related` | Other resource ids. This is what makes the library a graph rather than a list: a guide about a mistake can point at the lesson that fixes it. Ids that no longer resolve are dropped rather than drawn as dead rows. An index whose `related` lists two or more entries that each name only it back is a series: the library shows it as one card and its page lists the parts. Videos sharing a YouTube playlist are a series the same way, except build orders, which stay one card per map. |
| `approvedBy` | Who vouched for it. Rendered as "Reviewed by", never "official": accepting a guide is not the same as having checked every sentence, and a label implying otherwise is worse than none. Accepting a submission from the client sets it to the accepting GitHub login. |

### A video, a series, or a channel?

The library can hold a creator three ways, and which one is right follows from
the one thing this tab does that a browser cannot: recommend.

An entry with `maps: ["Twin Rivers"]` can be put in front of a player the day
after they played Twin Rivers. A channel entry never can: it has no map, no
rating band and no mode, so it can only ever be browsed to.

So:

- **Its own entry** when the video answers a specific, searchable question:
  this map, this position, this rating. Build orders and position guides are
  the clear case.
- **The channel** when it is ongoing production: casts, VODs, the game of the
  week. Each of those as an entry would be out of date by Friday, hundreds of
  them would drown the library, and not one of them could be recommended for
  anything in particular.

**A series is the middle case, and it is worth the entries.** Give each part
its own entry and leave the `list=` parameter on each url. Two entries carrying
the same playlist are two parts of one thing, and the tab draws the rest of the
series beside the player from that alone: no API key, no request, and the
titles are the ones this catalogue gives them. A playlist catalogued as a single
entry still plays through, but there is nothing to list beside it.

### Attaching a recorded run

A build order can carry a recording of somebody actually playing it, as the
`faf-bo/1` envelope the BO recorder's `bo2json` produces:

```json
{
  "id": "sladow-1v1-twin-rivers",
  "recordingUrl": "https://raw.githubusercontent.com/FAForeverRustClient/guides/main/runs/sladow-1v1-twin-rivers.json"
}
```

The client then draws the entry as three panes rather than one: the written
order, what happened and when, and the ground it happened on. Pointing at a
unit in one pane highlights it in the other.

The same trust rule as a guide applies, and for the same reason: an address
outside the repository this build is configured to trust is dropped where the
manifest is parsed, so it never becomes a request. Raw address again, because
the client reads the document itself.

**Nothing states this field yet.** The renderer ships ahead of the data: a run
has to be played with the recorder to exist at all, and no catalogued build
order has been. An entry without the field is unaffected and draws exactly as
it did before.

Two things the envelope decides, worth knowing before recording:

- The map pane needs `meta.map.sizeX` and `sizeZ`. A run recorded before those
  were written says so instead of drawing an empty square.
- Positions are already on the heightmap scale, so the client places them over
  the map's real vault preview with no transform. A recording of a map that is
  not in the vault still draws its routes, just without the terrain under them.

### Seton's Clutch is not 4v4

A mode is a matchmaker queue: `4v4` is the 4v4 queue and its leaderboard. FAF
keeps five ratings, and the client judges an entry by the one its modes name,
so a Seton's build order tagged `4v4` was measured against a queue its reader
may never have entered. Seton's is a lobby format with its own slots, builds
and meta, and a player looking for it is not looking for the queue.

So Seton's material says so, as a tag of its own:

```json
{ "gameModes": ["Seton's Clutch"], "maps": ["Setons Clutch"] }
```

It gets its own shelf and its own chip beside the queues. No leaderboard is
called that, so the entry is judged by the reader's overall rating, which is
the one a lobby game is rated on. The map is what puts it in front of a
Seton's player: the profile's recent maps come from their replays.

`custom` still resolves to the `global` leaderboard for anything else played
outside the matchmaker, so an older entry tagged that way keeps working.

### Reading a guide inside the client

A guide this repository hosts is fetched and rendered in the tab. Nothing else
is: every other entry is somebody else's page, behind their own styling, their
own login and their own frame policy, and those open in a browser.

Link a hosted guide by its **raw** address:

```json
{ "url": "https://raw.githubusercontent.com/FAForeverRustClient/guides/main/guides/x.md" }
```

Raw is what the client reads. A reader who presses the button to open it in a
browser anyway is sent to the `github.com/.../blob/...` address instead, which
is the rendered one; raw serves `text/plain`, which is a build order as a wall
of monospace.

The client decides for itself whether an entry is readable, by checking that
the address is Markdown in the repository that build is configured to trust. A
manifest cannot claim it: a catalogue is remote content, and the addresses in it
decide what is offered, never what the client is willing to fetch. That
conclusion travels to the UI as a `readable` field on the resource, and is
deliberately **not** written back into this file when a submission is accepted.

In the web client a video entry is played in the tab as well, through
`www.youtube-nocookie.com`, which is the only video host its frame policy
allows. An uploader who has disabled embedding gets a frame saying so. The
native client opens videos in the browser.

### Tagging a FAF lesson

`tutorialId` names a lesson of FAF's own tutorial API. The client no longer
reads that API into the library (dropped in early September 2026), so there is
no derived entry left for such a resource to replace, and nothing starts the
lesson from it. The field is still parsed. Do not use it for new entries: a
playable lesson is the next section.

### A lesson the catalogue holds itself

A lesson can also live in the catalogue repository: a scripted map folder under
`lessons/<folder>/`, which the client downloads and starts from the Training
tab. The entry names the folder and its files and nothing else:

```json
{
  "id": "lesson-gunships-against-flak",
  "title": "Gunships against flak",
  "kind": "lesson",
  "lesson": {
    "folder": "FAF_Lesson_Gunships_01",
    "files": [
      "FAF_Lesson_Gunships_01_scenario.lua",
      "FAF_Lesson_Gunships_01_save.lua",
      "FAF_Lesson_Gunships_01_script.lua",
      "FAF_Lesson_Gunships_01_strings.lua",
      "FAF_Lesson_Gunships_01_operation.lua"
    ]
  }
}
```

Starting one:

1. refuses while Forged Alliance runs, as a tutorial does;
2. patches the `faf` featured mod. Not `tutorials`: a lesson is written against
   the base game's Lua, which every install has;
3. downloads every listed file from
   `raw.githubusercontent.com/<FAF_GUIDES_REPO>/<branch>/lessons/<folder>/<file>`
   into the player's maps folder, fresh each time, and swaps the folder in
   only once all of them arrived. `<branch>` is the one the catalogue is read
   from, `main` by default, so a lesson under review can be played by pointing
   `FAF_TRAINING_CATALOGUE_URL` at its branch's `catalogue.json`;
4. starts the game offline with `/map <folder>`.

**Addresses are never stated.** The client builds them from the folder and file
names inside the repository it trusts, for the reason a guide's address is
checked: a manifest is remote content. A folder may hold letters, digits and
underscores, a file those plus dots and hyphens, and every file must start with
`<folder>_`. A package that breaks this is dropped where the manifest is parsed,
so the entry stays in the library as a lesson that cannot start.

**The result is a line in the game log.** When the game closes, the client reads
the last line of this shape from the log it gave the game:

```
FAF_LESSON_RESULT lesson=<folder> stars=<n> max=<n> seconds=<n>
```

It keeps the best run (more stars, then the quicker time), the last run and how
many runs finished, in the data directory on this machine and nowhere else. An
offline game's result is whatever its own log says: good enough for a personal
best, worthless for a leaderboard. A run closed before its debrief wrote nothing
and is recorded as no result.

How to write a lesson is the guides repository's `lessons/README.md`. Its
`validate.mjs` checks that every listed file exists, that every file in the
folder is listed, and that the scenario points at its own folder.

---

## Submissions and moderation

Both halves run inside the client. This section is the contract between them.

### What a submission looks like

A submission is a GitHub issue whose title starts with `Training submission:`.
The queue goes by that prefix, not by the `training-submission` label: GitHub
silently drops the `labels` parameter of a prefilled new-issue link when the
person opening it is not a collaborator, so a label filter hides exactly the
submissions that come from players. The label is still added when the client
closes an issue. Its body is a
**filled-in form**, which is exactly what GitHub renders when somebody answers
an issue form: a `### ` heading per field, then the answer.

```
### Summary

Four mexes, then land. What to do differently in the middle.

### Link

_No response_

### Guide

## Opening

Four mexes, then a land factory.

### Type

Build order

### Topics

- [x] Build orders
- [x] Economy

### Rating from

700
```

That one shape serves both submission paths. The client writes it when it opens
an issue itself; GitHub writes it when somebody fills in
`.github/ISSUE_TEMPLATE/training-submission.yml`. The queue never has to know
which it is reading, and a maintainer can accept either in one press.

**No JSON, and no id.** An earlier version of this put a serialised catalogue
entry in a fenced block and asked the submitter to edit it, which is the wrong
surface for the one job that has to be easy. The author writes prose and picks
from lists; the id is derived from the issue title, because an id is a file
name and the key `related` points at, and asking a submitter to invent a stable
identifier is asking the wrong person. A maintainer who wants a different id
edits the title before accepting.

The field labels are a contract between `mod field` in
`crates/faf-domain/src/state/guides.rs` and the `label:` values in the issue
form. Renaming one on either side alone silently drops that answer from every
submission opened in a browser. The dropdown options are the same strings
`kind_label` and `level_label` produce, and the parser reads them back through
those same functions, so there is one table rather than two that can disagree.

Two answers mean something specific:

- `_No response_` is how GitHub writes an unanswered optional field, and it
  reads back as absent rather than as that literal string.
- `Any` on the level dropdown is a real answer, not a missing one. The
  catalogue treats an unstated level as an open band, so one option covers
  both.

An issue somebody typed freehand carries no form at all. It is still listed and
still readable in the queue; it just cannot be accepted in one step, and the
client says so rather than offering a button that would do nothing.

### A guide with pictures: a pull request

A guide written in the client is not an issue but a pull request, because it is
a file and may carry pictures. An issue's body is capped at 65,536 characters
and the API takes no attachments, so neither a long guide nor a screenshot
could travel that way. A link alone, with nothing written, is still an issue.

Sending one builds a single commit through the Git data API, on top of the
catalogue's `main`:

```
guides/<id>.md                    the guide
guides/images/<id>/<name>.png     each picture it shows
```

The editor writes a picture as `images/<name>`, relative to the guide, because
the id is not known until the guide is sent. Sending rewrites those references
to `images/<id>/<name>`, which is where the file sits relative to
`guides/<id>.md`; that is also how GitHub's own Markdown view reads the path,
so the pull request shows the pictures in place. A picture that was attached
and then deleted from the text is not committed.

Pictures are PNG, JPEG, GIF or WebP, recognised by their bytes rather than
their names; at most 5 MB each, 20 per guide and 25 MB together. A picture's
name is lowercase letters, digits and hyphens plus its extension. The form
names files that way, and the backend refuses anything else rather than
renaming it, so the name the text refers to and the file's name stay one thing.

The commit goes on a branch `submission/<id>-<time>`: in the repository itself
for somebody who may push to it, otherwise in the author's own fork, which the
client creates if there is none and allows maintainers to edit. The pull
request's body is the same filled-in form as an issue's, with the guide field
pointing at the file.

The queue lists open pull requests whose title starts with
`Training submission:` next to the issues. For each one it reads the changed
files and the guide itself at the head commit, from the raw host rather than
through the API. The guide's pictures resolve against that address, so a
trainer sees them before anything is merged.

**What may be accepted in one press.** A pull request that adds exactly one
`guides/<id>.md` and pictures under `guides/images/<id>/`, and nothing else.
Accepting merges, and a merge takes every file: a pull request that also
changes the catalogue, the repository's checks or anybody else's guide is
listed with the files named and has to be reviewed on GitHub. So does one that
modifies or renames a file rather than adding it.

**What accepting a pull request does.**

1. Checks the pull request still points at the commit the queue read, and
   refuses if it has moved on: what the trainer read is what goes in.
2. Squash-merges exactly that commit (`sha` is sent with the merge, so GitHub
   refuses too if it moved in between).
3. Adds the entry to `catalogue.json` exactly as for an issue, with its `url`
   pointing at the guide's raw address. The guide file is already there byte
   for byte, so it is not written again.
4. Comments where it landed, labels it, and removes the branch if it lived in
   the repository itself.

It is as safe to repeat as an issue's accept: a merged pull request is not
merged again, and the comment marker says whether the catalogue step is done.
Declining comments the reason and closes the pull request.

### What accepting does

1. commits `guides/<id>.md`, if the submission carried a written guide, and
   points the entry's `url` at its raw address;
2. reads `catalogue.json`, adds the entry (replacing an entry with the same id,
   so a corrected resubmission does not produce two), commits it;
3. comments on the issue saying where it landed, and closes it.

The commit is guarded by the file's content hash: if somebody committed in
between, GitHub refuses (409, or 422 for a stale hash) rather than overwriting
them, and the client re-reads and retries once. The retry goes by the HTTP
status, never by GitHub's wording. Declining comments the reason and closes the
issue.

Before anything is written the client checks three things, so a refusal
leaves the repository as it was:

- **Permission.** The account's permission on the repository is read first.
  Accepting needs push, declining needs triage or more. Without it nothing is
  committed and, in particular, no "declined" comment is posted.
- **The entry is valid.** The same per-entry rules as the repository's
  `.github/validate.mjs`: an id in the right shape, a title, a link that is
  `https://`, and a rating band whose minimum is not above its maximum. An
  entry that would turn the repository's CI red is refused with the reason.
- **The id is free.** The id is the slug of the title (Cyrillic and accented
  letters transliterated, `guide-<issue number>` when nothing usable is
  left). If that id is already in the catalogue or under `guides/`, `-2`,
  `-3` and so on are tried, so accepting never replaces an existing entry.

Accepting and declining are safe to repeat. Each verdict comment carries a
hidden marker, a write whose content is unchanged is skipped, and a closed
issue that already carries the verdict is reported as done. If a step fails
after the commit (the comment, say), the error says what landed and that
pressing the same button again finishes it. An issue that was declined cannot
be accepted, and the other way round.

Closing changes the issue's state and adds labels. It never replaces the
label set, so labels a maintainer put on the issue survive.

The queue reads up to ten pages of 100 issues each, and as many of open pull
requests.

One cosmetic consequence worth knowing: the client re-serialises
`catalogue.json` through a JSON parser, which sorts object keys. The first
accepted submission will therefore reorder the whole file once, and it stays
stable afterwards. Comment keys (`//`) and anything else the client does not
model survive: the document is patched as a generic JSON value, never round
tripped through the client's own types.

### Who may accept

GitHub decides. The client draws the accept and decline buttons for anyone
signed in, and a commit from an account that is not a collaborator is refused
by GitHub, whose sentence is shown verbatim. That is the same rule the client
follows everywhere else: an identity decides whether a control is *drawn* and
never whether an operation is allowed. The audit trail is the commit log.

So the maintainer list is the repository's collaborator list. Adding a trainer
to the training team is `Settings > Collaborators`, and nothing in the client
needs to change.

---

## Registering the GitHub app

The client signs in with GitHub's **device flow**, which is the same shape as
its FAF login: the player is shown a short code, types it on github.com, and
the client receives a token it puts in the OS keyring. It never sees a
password.

That needs an OAuth app, which is five minutes and free:

1. **Settings > Developer settings > OAuth Apps > New OAuth App** on the
   `FAForeverRustClient` organisation.
2. Application name: something a player will recognise in the authorisation
   screen, e.g. `FAF Client (training catalogue)`. Homepage URL: this
   repository. The callback URL is not used by the device flow but the form
   requires one; the repository's URL is fine.
3. On the app's page, tick **Enable Device Flow**. Without it GitHub answers
   the device-code request with an error, and the sign-in button will report
   it.
4. Copy the **Client ID**. It is not a secret (the device flow has no client
   secret, which is exactly why it suits a desktop client that cannot keep
   one), so the shipped one lives in `infra/guides.rs` and nothing needs
   setting. `FAF_GUIDES_GITHUB_CLIENT_ID` overrides it for a fork or a test
   app.

The app in use is `FAForever RustClient (training catalogue)` on the
`FAForeverRustClient` organisation, client id `Ov23li9p0m7RMbNfLUgv`.

Leave **Expire user access tokens** off. With it on, GitHub issues tokens that
die after eight hours and expects the client to refresh them; the client does
not, so a maintainer would be asked to sign in again every working day. That is
a graceful failure rather than a broken one (a dead token is dropped and the
sign-in button comes back), but it is friction for no gain on a token scoped to
one public repository.

The token is requested with the `public_repo` scope, the narrowest one that can
commit to a public repository and comment on its issues. `repo` would
additionally hand over every private repository the account can see, which a
game client has no business holding.

A build with the client id emptied still lists the queue (open issues on a
public repository need no token) and says plainly that it was not configured
with a GitHub app, so accepting has to happen on GitHub.

### Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `FAF_TRAINING_CATALOGUE_URL` | `https://raw.githubusercontent.com/FAForeverRustClient/guides/main/catalogue.json` | Where the client reads `catalogue.json`. Unset, it reads this repository. Set to an empty value, the remote catalogue is off: no request is made and the snapshot shipped in the client is shown. |
| `FAF_GUIDES_GITHUB_CLIENT_ID` | `Ov23li9p0m7RMbNfLUgv` | The OAuth app above. Set it empty to turn catalogue maintenance off in a build. |
| `FAF_GUIDES_REPO` | `FAForeverRustClient/guides` | The repository submissions and commits go to. |
| `FAF_GUIDES_API_BASE` | `https://api.github.com` | For a GitHub Enterprise host or a test double. |
| `FAF_GUIDES_OAUTH_BASE` | `https://github.com` | The same, for the device flow. |
