import assert from "node:assert/strict";
import { test } from "node:test";

import { textViolations } from "./check-text-rules.mjs";
import { planLanes, shortened } from "./check.mjs";
import { selectChecks } from "./ci-changes.mjs";

const names = (paths, options) => planLanes(selectChecks(paths), options).flat().map((step) => step.name);

test("a documentation change runs the policy checks and nothing slow", () => {
  assert.deepEqual(names(["docs/README.md"]), [
    "architecture", "text rules", "changelog snippets", "untranslated strings", "script tests",
  ]);
});

test("a frontend change adds the frontend checks and no cargo", () => {
  const steps = names(["ui/src/App.tsx"]);
  for (const step of ["typecheck", "eslint", "vitest", "vite build"]) assert.ok(steps.includes(step), step);
  assert.ok(!steps.some((step) => step.startsWith("cargo") || step === "clippy"));
});

test("quick leaves the slow checks out and keeps the formatting", () => {
  const steps = names(["crates/faf-domain/src/lib.rs"], { quick: true });
  assert.ok(steps.includes("cargo fmt"));
  for (const step of ["clippy", "cargo test", "vite build", "bindings"]) assert.ok(!steps.includes(step), step);
});

test("everything cargo does is in one lane", () => {
  const lanes = planLanes(selectChecks(["crates/faf-domain/src/lib.rs"]));
  assert.equal(lanes.filter((lane) => lane.some((step) => step.command[0] === "cargo")).length, 1);
});

test("the text rules find an em dash and a colour outside the tokens", () => {
  assert.equal(textViolations("docs/a.md", "one \u2014 two").length, 1);
  assert.equal(textViolations("scripts/a.mjs", "one \u2014 two").length, 0);
  assert.equal(textViolations("ui/src/a.css", "a { color: #fff; }").length, 1);
  assert.equal(textViolations("ui/src/design-system/tokens.css", "a { color: #fff; }").length, 0);
});

test("a long output keeps its two ends", () => {
  const lines = Array.from({ length: 100 }, (_, index) => String(index));
  assert.equal(shortened(lines.join("\n"), 2), "0\n1\n... 96 lines left out ...\n98\n99");
  assert.equal(shortened("one\ntwo\n"), "one\ntwo");
});
