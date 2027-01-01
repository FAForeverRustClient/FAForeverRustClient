import { describe, expect, it } from "vitest";
import { MOD_PRESET_BUTTONS, MOD_PRESETS, effectiveModType, shownModPreset } from "./modVaultFilters";

describe("mod vault categories", () => {
  it("reads the retired presets as All mods while retaining the type filter", () => {
    expect(effectiveModType("ui", "all")).toBe("ui");
    expect(shownModPreset("ui")).toBe("all");
    expect(effectiveModType("newest", "sim")).toBe("sim");
    expect(shownModPreset("newest")).toBe("all");
  });

  it("only offers collections as buttons and still recognises saved presets", () => {
    expect(MOD_PRESET_BUTTONS.map(([key]) => key)).toEqual(["all", "recommended", "mine", "favorites"]);
    expect(MOD_PRESETS.map(([key]) => key)).toEqual(expect.arrayContaining(["ui", "newest", "rating"]));
  });
});
