import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { builtInstallers, publicKeyOf, readPrivateKey, releaseKey, signInstallers, TRUSTED_KEYS_FILE, trustedKeys } from "./installer-signatures.mjs";

const SCRIPT = resolve(import.meta.dirname, "installer-signatures.mjs");
/** A private key for tests, as a file by `new-key` holds it: the Ed25519 header of PKCS#8 and a fixed seed. */
const testKey = (seed) => Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.alloc(32, seed)]).toString("base64");

const sha256 = "ab".repeat(32);
const setup = { name: "FAForever.Client_1.3.0_x64-setup.exe", digest: `sha256:${sha256}` };
const release = { version: "1.3.0", assets: [setup], built: [sha256], privateKey: readPrivateKey(testKey(7)) };

describe("signInstallers", () => {
  it("signs what the client checks", () => {
    // The same line is in the tests of client_update/signature.rs.
    expect(signInstallers(release)).toBe(
      "SdKefOgABKaBTGlb2B0shRq54HlT8FvKsngNmInkIN6AqDkbaZGrdpisg6fLDWVvCIV8zmEgI/u0Pd6C3F3aDQ== FAForever.Client_1.3.0_x64-setup.exe\n");
  });

  it("gives every platform's installers a line and leaves the other assets out", () => {
    const names = ["a-setup.exe", "a.msi", "a.AppImage", "a.deb", "a.rpm", "a-native.tar.gz", "a.apk", "installer-signatures.txt"];
    const signatures = signInstallers({ ...release, assets: names.map((name) => ({ ...setup, name })) });
    expect(signatures.trimEnd().split("\n").map((line) => line.split(" ")[1])).toEqual(names.slice(0, 5));
  });

  it("refuses an installer this run did not build", () => {
    const swapped = { ...setup, digest: `sha256:${"cd".repeat(32)}` };
    expect(() => signInstallers({ ...release, assets: [swapped] })).toThrow("not a file this run built");
    expect(() => signInstallers({ ...release, built: [] })).toThrow("not a file this run built");
    expect(() => signInstallers({ ...release, assets: [{ ...setup, digest: null }] })).toThrow("no checksum");
    expect(() => signInstallers({ ...release, assets: [{ ...setup, name: "a\nb-setup.exe" }] })).toThrow("no name");
    expect(() => signInstallers({ ...release, assets: [] })).toThrow("no installers");
  });
});

it("finds an installer swapped after signing without needing the key", () => {
  const { assets, built } = release;
  expect(builtInstallers({ assets, built })).toEqual([{ name: setup.name, sha256 }]);
  const swapped = { ...setup, digest: `sha256:${"cd".repeat(32)}` };
  expect(() => builtInstallers({ assets: [setup, { ...swapped, name: "other.msi" }], built })).toThrow("other.msi is not a file this run built");
});

describe("releaseKey", () => {
  const trusted = [publicKeyOf(readPrivateKey(testKey(7)))];

  it("leaves a release unsigned only while clients trust no key", () => {
    expect(releaseKey([], undefined)).toBeNull();
    expect(releaseKey([], testKey(7))).toBeNull();
    expect(() => releaseKey(trusted, undefined)).toThrow("not set");
    expect(() => releaseKey(trusted, "")).toThrow("not set");
  });

  it("takes only the private half of a trusted key", () => {
    expect(publicKeyOf(releaseKey(trusted, `${testKey(7)}\r\n`))).toBe(trusted[0]);
    expect(() => releaseKey(trusted, testKey(9))).toThrow("belongs to no key");
    expect(() => releaseKey(trusted, "not a key")).toThrow("not a key made by");
  });
});

it("reads only keys the client can use from the shipped list", () => {
  const shipped = trustedKeys(readFileSync(resolve(import.meta.dirname, "..", TRUSTED_KEYS_FILE), "utf8"));
  for (const key of shipped) expect(Buffer.from(key, "base64")).toHaveLength(32);
  expect(trustedKeys("# a comment\r\n\r\nkey\r\n")).toEqual(["key"]);
});

it("makes a key that signs, and never writes over one", () => {
  const directory = mkdtempSync(join(tmpdir(), "faf-signing-key-"));
  try {
    const file = join(directory, "key.txt");
    const run = (path) => spawnSync(process.execPath, [SCRIPT, "new-key", path], { encoding: "utf8" });
    const made = run(file);
    expect(made.status).toBe(0);
    const secret = readFileSync(file, "utf8");
    expect(made.stdout).toContain(publicKeyOf(readPrivateKey(secret)));
    expect(made.stdout).not.toContain(secret.trim());

    expect(run(file).status).toBe(1);
    expect(readFileSync(file, "utf8")).toBe(secret);
    expect(run(resolve(import.meta.dirname, "key.txt")).stderr).toContain("outside the repository");
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
