// The local FAF stack for the end-to-end tests: `node e2e/stack.mjs up|down|status|logs`.
import { execFileSync } from "node:child_process";
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const LOCAL = join(HERE, ".local");
const PRIVATE_KEY = join(LOCAL, "private.pem");
const JWKS = join(LOCAL, "public", "jwks.json");
const TEST_DATA = join(LOCAL, "test-data.sql");
const TEST_DATA_URL = `https://raw.githubusercontent.com/FAForever/db/${process.env.DB_VERSION ?? "v150"}/test-data.sql`;
const READY_TIMEOUT_MS = 120_000;

export const LOBBY_URL = "ws://localhost:18003/";

const HEALTH = {
  broker: "http://127.0.0.1:19001/q/health",
  "lobby-server": "http://127.0.0.1:19002/ready",
  "game-service": "http://127.0.0.1:19003/q/health",
  "player-service": "http://127.0.0.1:19004/q/health",
  "rating-service": "http://127.0.0.1:19005/q/health",
};

function compose(...args) {
  execFileSync("docker", ["compose", "-f", join(HERE, "compose.yaml"), ...args], { stdio: "inherit" });
}

/** Make the key the test tokens are signed with. It is only good for this stack. */
function ensureKeys() {
  if (existsSync(PRIVATE_KEY) && existsSync(JWKS)) return;
  mkdirSync(dirname(JWKS), { recursive: true });
  const { privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  writeFileSync(PRIVATE_KEY, privateKey.export({ type: "pkcs8", format: "pem" }));
  const jwk = createPublicKey(privateKey).export({ format: "jwk" });
  writeFileSync(JWKS, JSON.stringify({ keys: [{ ...jwk, kid: "e2e", use: "sig", alg: "RS256" }] }));
}

/** An access token as Hydra would issue it to the player with this id. */
export function accessToken(playerId) {
  const encode = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");
  const now = Math.floor(Date.now() / 1000);
  const head = encode({ alg: "RS256", typ: "JWT", kid: "e2e" });
  const body = encode({ iss: "http://faf-e2e", sub: String(playerId), scp: ["lobby"], iat: now, exp: now + 3600 });
  const signature = sign("sha256", Buffer.from(`${head}.${body}`), createPrivateKey(readFileSync(PRIVATE_KEY)));
  return `${head}.${body}.${signature.toString("base64url")}`;
}

async function downloadTestData() {
  const response = await fetch(TEST_DATA_URL);
  if (!response.ok) throw new Error(`${TEST_DATA_URL} answered ${response.status}`);
  mkdirSync(LOCAL, { recursive: true });
  writeFileSync(TEST_DATA, await response.text());
}

async function answers(url) {
  try {
    return (await fetch(url, { signal: AbortSignal.timeout(2000) })).ok;
  } catch {
    return false;
  }
}

async function waitUntilReady() {
  const deadline = Date.now() + READY_TIMEOUT_MS;
  let waiting = Object.keys(HEALTH);
  while (waiting.length > 0) {
    const ready = await Promise.all(waiting.map((name) => answers(HEALTH[name])));
    waiting = waiting.filter((_, index) => !ready[index]);
    if (waiting.length === 0) break;
    if (Date.now() > deadline) throw new Error(`not ready in time: ${waiting.join(", ")}`);
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
}

async function main(command) {
  switch (command) {
    case "up":
      ensureKeys();
      await downloadTestData();
      compose("up", "--detach");
      await waitUntilReady();
      console.log(`The stack is ready. Lobby: ${LOBBY_URL}`);
      break;
    case "down":
      compose("down", "--volumes");
      break;
    case "status":
      compose("ps", "--all");
      break;
    case "logs":
      compose("logs", "--tail", "100");
      break;
    default:
      throw new Error("usage: node e2e/stack.mjs up|down|status|logs");
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    await main(process.argv[2]);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
