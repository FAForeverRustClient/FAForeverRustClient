import { describe, expect, it } from "vitest";
import { localize } from "../shared/region";
import helpers from "./__fixtures__/reducer-conformance-helpers.json";

describe("regional addresses", () => {
  it.each(helpers.regionalAddresses)("matches the backend for $address", ({ address, expected }) => {
    expect(localize(address, "russia")).toBe(expected);
    expect(localize(address, "default")).toBe(address);
  });
});
