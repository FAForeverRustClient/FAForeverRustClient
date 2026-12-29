// The newest published version of every FAF image the stack can swap, as
// `NAME=version` lines: `node e2e/newest-versions.mjs >> "$GITHUB_ENV"`.
// Release candidates count, so that a problem shows before the release.
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";

const IMAGES = {
  BROKER_VERSION: "faf-message-broker",
  SERVER_VERSION: "faf-python-server",
  GAME_SERVICE_VERSION: "faf-game-service",
  PLAYER_SERVICE_VERSION: "faf-player-service",
  RATING_SERVICE_VERSION: "faf-rating-service",
  DB_VERSION: "faf-db-migrations",
};

/** `v1.20.0-RC1` as numbers that compare in order; null for a tag like `main`. */
function parse(tag) {
  const match = /^v?(\d+)(?:\.(\d+)\.(\d+))?(?:-rc(\d+))?$/i.exec(tag);
  if (!match) return null;
  const [, major, minor = 0, patch = 0, candidate = Infinity] = match;
  return [major, minor, patch, candidate].map(Number);
}

/** The highest version among the tags. A release is above its candidates. */
export function newest(tags) {
  const versions = tags.map((tag) => ({ tag, parts: parse(tag) })).filter(({ parts }) => parts);
  versions.sort((a, b) => {
    const at = a.parts.findIndex((part, index) => part !== b.parts[index]);
    return at < 0 ? 0 : b.parts[at] - a.parts[at];
  });
  return versions[0]?.tag;
}

async function newestOf(image) {
  const url = `https://hub.docker.com/v2/repositories/faforever/${image}/tags?page_size=100&ordering=last_updated`;
  const response = await fetch(url, { signal: AbortSignal.timeout(30_000) });
  if (!response.ok) throw new Error(`${url} answered ${response.status}`);
  const { results } = await response.json();
  const version = newest(results.map(({ name }) => name));
  if (!version) throw new Error(`${image} has no released version`);
  return version;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  try {
    const lines = await Promise.all(
      Object.entries(IMAGES).map(async ([name, image]) => `${name}=${await newestOf(image)}`),
    );
    console.log(lines.join("\n"));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
