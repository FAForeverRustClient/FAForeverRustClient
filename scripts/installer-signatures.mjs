// Signs a release's installers, so that a client can tell one the maintainers
// made from one somebody else put into the release. docs/update-signing.md
// describes the whole arrangement; the client's half is
// crates/faf-app/src/infra/client_update/signature.rs.
//
//   node scripts/installer-signatures.mjs new-key <file>   make a signing key
//   node scripts/installer-signatures.mjs check            is this release to be signed, and can it be?
//   node scripts/installer-signatures.mjs sign <version> <assets>
//   node scripts/installer-signatures.mjs verify <assets>   are the installers still the ones this run built?
//
// `check` and `sign` run in the Release workflow and read the private key from
// UPDATE_SIGNING_KEY. Node's own crypto does the work: the job that holds the
// key installs no packages.
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { isAbsolute, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(import.meta.dirname, "..");
export const TRUSTED_KEYS_FILE = "crates/faf-app/src/infra/client_update/signature/trusted-keys.txt";

/** What an installer's name ends in, on any platform: the client's `ASSET_SUFFIXES`. */
const INSTALLER_ENDINGS = ["-setup.exe", ".msi", ".AppImage", ".deb", ".rpm"];

/** The keys clients trust, base64, from the text of `trusted-keys.txt`. */
export function trustedKeys(text) {
  return text.split("\n").map((line) => line.trim()).filter((line) => line && !line.startsWith("#"));
}

/** A private key as `new-key` writes it: PKCS#8, base64, on one line. */
export function readPrivateKey(text) {
  let key;
  try {
    key = createPrivateKey({ key: Buffer.from(text.trim(), "base64"), format: "der", type: "pkcs8" });
  } catch {
    // Without the parser's own words, which must not end up in a public log.
    throw new Error("UPDATE_SIGNING_KEY is not a key made by `new-key`.");
  }
  if (key.asymmetricKeyType !== "ed25519") throw new Error("UPDATE_SIGNING_KEY is not an Ed25519 key.");
  return key;
}

/** The public half as `trusted-keys.txt` lists it. */
export function publicKeyOf(privateKey) {
  const { x } = createPublicKey(privateKey).export({ format: "jwk" });
  return Buffer.from(x, "base64url").toString("base64");
}

/**
 * What is signed. The version and the name are in it so that an old installer
 * cannot be offered as a new release. `statement` in signature.rs builds the
 * same text, and a test on each side holds both to the same signature.
 */
export function statement(version, name, sha256) {
  return `FAForever Client installer\n${version}\n${name}\n${sha256}\n`;
}

/**
 * The installers of a release, each with its name and checksum.
 *
 * `assets` is what the release holds, `built` the checksums the build jobs
 * reported. An installer nobody built in this run is refused: whoever can
 * write to the draft could have put it there.
 */
export function builtInstallers({ assets, built }) {
  const installers = assets.filter(({ name }) => INSTALLER_ENDINGS.some((ending) => name.endsWith(ending)));
  if (installers.length === 0) throw new Error("The release holds no installers.");
  return installers.map(({ name, digest }) => {
    if (/\s/.test(name)) throw new Error(`${JSON.stringify(name)} is no name for a release asset.`);
    const sha256 = /^sha256:([0-9a-f]{64})$/.exec(digest ?? "")?.[1];
    if (!sha256) throw new Error(`GitHub gives no checksum for ${name}.`);
    if (!built.includes(sha256)) throw new Error(`${name} is not a file this run built.`);
    return { name, sha256 };
  });
}

/**
 * The signature file of a release: a line per installer, its signature and its
 * name. Refuses what `builtInstallers` refuses.
 */
export function signInstallers({ version, assets, built, privateKey }) {
  return builtInstallers({ assets, built }).map(({ name, sha256 }) => {
    const signature = sign(null, Buffer.from(statement(version, name, sha256)), privateKey);
    return `${signature.toString("base64")} ${name}\n`;
  }).join("");
}

/**
 * The key to sign this release with, or `null` when clients trust none yet and
 * the release goes out unsigned. Clients that trust a key install nothing
 * without it, so a release that cannot be signed must not be built.
 */
export function releaseKey(trusted, secret) {
  if (trusted.length === 0) return null;
  if (!secret) throw new Error(`UPDATE_SIGNING_KEY is not set, but ${TRUSTED_KEYS_FILE} lists a key.`);
  const privateKey = readPrivateKey(secret);
  if (!trusted.includes(publicKeyOf(privateKey))) {
    throw new Error(`UPDATE_SIGNING_KEY belongs to no key in ${TRUSTED_KEYS_FILE}.`);
  }
  return privateKey;
}

function newKey(file) {
  if (!file) throw new Error("Name the file to write the private key to.");
  const path = resolve(file);
  const inside = relative(ROOT, path);
  if (!inside.startsWith("..") && !isAbsolute(inside)) {
    throw new Error("Choose a file outside the repository: the private key must never be committed.");
  }
  const { privateKey } = generateKeyPairSync("ed25519");
  // `wx`: never over an existing file, which may be the only copy of a key.
  writeFileSync(path, `${privateKey.export({ format: "der", type: "pkcs8" }).toString("base64")}\n`, { flag: "wx", mode: 0o600 });
  console.log(`Private key: ${path}`);
  console.log(`Public key, for ${TRUSTED_KEYS_FILE}:`);
  console.log(publicKeyOf(privateKey));
}

/** What the release holds, from the workflow's listing: a JSON object per line. */
function readAssets(file) {
  return readFileSync(file, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
}

function main([command, ...args]) {
  const trusted = () => trustedKeys(readFileSync(resolve(ROOT, TRUSTED_KEYS_FILE), "utf8"));
  const secret = process.env.UPDATE_SIGNING_KEY;
  const built = (process.env.BUILT_SHA256 ?? "").split(/\s+/).filter(Boolean);
  switch (command) {
    case "new-key":
      newKey(args[0]);
      break;
    case "check": {
      const signed = releaseKey(trusted(), secret) !== null;
      console.log(signed ? "The installers will be signed." : "Clients trust no key yet: the installers will not be signed.");
      if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `signed=${signed}\n`);
      break;
    }
    case "sign": {
      const [version, assetsFile] = args;
      if (!version || !assetsFile) throw new Error("Usage: sign <version> <assets>");
      const privateKey = releaseKey(trusted(), secret);
      if (!privateKey) throw new Error("There is no trusted key to sign with.");
      process.stdout.write(signInstallers({ version, assets: readAssets(assetsFile), built, privateKey }));
      break;
    }
    case "verify": {
      const [assetsFile] = args;
      if (!assetsFile) throw new Error("Usage: verify <assets>");
      for (const { name } of builtInstallers({ assets: readAssets(assetsFile), built })) console.log(`${name} is as this run built it.`);
      break;
    }
    default:
      throw new Error("Usage: node scripts/installer-signatures.mjs new-key <file> | check | sign <version> <assets> | verify <assets>");
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`${process.env.GITHUB_ACTIONS ? "::error::" : ""}${error.message}`);
    process.exit(1);
  }
}
