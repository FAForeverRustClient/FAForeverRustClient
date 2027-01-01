import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { EMPTY_REPLAY_QUERY } from "../../../shared/replayQuery";
import { VaultSearch } from "./VaultSearch";

describe("VaultSearch", () => {
  it("keeps the search compact until more filters are requested", () => {
    const markup = renderToStaticMarkup(
      <VaultSearch
        featuredMods={["faf"]}
        leaderboards={[]}
        self="TestPlayer"
        friends={["Nuggets", "wilson_"]}
        initialQuery={EMPTY_REPLAY_QUERY}
        onSearch={() => undefined}
      />,
    );

    expect(markup).toContain('type="submit"');
    expect(markup).toContain('aria-expanded="false"');
    expect(markup).not.toContain("Sort by");
    expect(markup).toContain("Game mode");
    // The hidden advanced form stays mounted so tab changes do not discard drafts.
    expect(markup).toContain('hidden="" class="vault-search-advanced search-panel-advanced"');
    expect(markup).toContain('placeholder="Game title"');
  });
});
