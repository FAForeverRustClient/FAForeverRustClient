import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LocalReplaySearch } from "./LocalReplaySearch";
import { EMPTY_LOCAL_REPLAY_QUERY } from "./localReplayQuery";

describe("LocalReplaySearch", () => {
  it("uses the online vault search structure and core replay filters", () => {
    const markup = renderToStaticMarkup(
      <LocalReplaySearch
        initialQuery={EMPTY_LOCAL_REPLAY_QUERY}
        self="TestPlayer"
        featuredMods={["faf"]}
        onSearch={() => undefined}
      />,
    );

    for (const name of ["Player", "Map", "Replay ID"]) {
      expect(markup).toContain(`placeholder="${name}"`);
      expect(markup).toContain(`aria-label="${name}"`);
    }
    expect(markup).toContain("Game mode");
    expect(markup).not.toContain("Rating");
    expect(markup).not.toContain("Sort by");
    expect(markup).toContain("My replays");
    expect(markup).toContain("More filters");
  });
});
