import assert from "node:assert/strict";
import { test } from "node:test";
import { newest } from "./newest-versions.mjs";

test("versions compare as numbers, and branch tags are no versions", () => {
  assert.equal(newest(["main", "latest", "1.9.0", "1.10.0", "feat-login-avatar-id-sync"]), "1.10.0");
  assert.equal(newest(["v149", "develop", "v150", "v99"]), "v150");
  assert.equal(newest(["main"]), undefined);
});

test("a release candidate counts until its release is out", () => {
  assert.equal(newest(["v1.20.0", "v1.21.0-RC1", "v1.21.0-RC2"]), "v1.21.0-RC2");
  assert.equal(newest(["1.0.0-rc4", "1.0.0", "1.0.0-rc10"]), "1.0.0");
});
