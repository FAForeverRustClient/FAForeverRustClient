import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { InstalledMap, VaultMap } from "../ipc/bindings";
import {
  GENERATED_MAP_PLACEHOLDER_URL,
  OFFICIAL_BASE_MAPS,
  effectiveReplayMapName,
  extractGeneratedMapSeed,
  findVaultMapByFolder,
  isGeneratedMap,
  mapPresentation,
  mapSize,
  mapSizeOf,
  mapThumbnailCandidates,
  playableBoundsFor,
} from "./mapPresentation";
import { playableBoundsClipPath } from "./playableBounds";

// Inside the desktop shell or not, per test. Outside, which is every test that
// does not ask, `native.officialMapPreviewUrl` has no scheme to offer.
const shell = vi.hoisted(() => ({ inside: false }));
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tauri-apps/api/core")>()),
  isTauri: () => shell.inside,
  // What Tauri answers on Windows.
  convertFileSrc: (path: string, scheme = "asset") => `http://${scheme}.localhost/${encodeURIComponent(path)}`,
}));

describe("mapPresentation", () => {
  it("recognizes generated map names in snake_case and formatted variants", () => {
    expect(
      isGeneratedMap(
        "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko",
      ),
    ).toBe(true);
    expect(
      isGeneratedMap(
        "Neroxis Map Generator 1.21.2 Ybufyzg64pai2 Aqfqeai Aaaaaadkqocko",
      ),
    ).toBe(true);
    expect(isGeneratedMap("neroxis_v1")).toBe(true);
    expect(isGeneratedMap("scmp_001")).toBe(false);
    expect(isGeneratedMap("Seton's Clutch")).toBe(false);
    expect(isGeneratedMap("")).toBe(false);
  });

  it("returns the mapgen placeholder for generated map candidates", () => {
    const candidates = mapThumbnailCandidates(
      [],
      "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko",
    );
    expect(candidates).toEqual([GENERATED_MAP_PLACEHOLDER_URL]);
  });

  it("includes local generated preview when available", () => {
    const candidates = mapThumbnailCandidates(
      [],
      "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko",
      false,
      undefined,
      "data:image/png;base64,previewdata",
    );
    expect(candidates).toEqual([
      "data:image/png;base64,previewdata",
      GENERATED_MAP_PLACEHOLDER_URL,
    ]);
  });

  it("prioritizes generatedPreview over custom replay thumbnail URL for generated maps", () => {
    const candidates = mapThumbnailCandidates(
      [],
      "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko",
      false,
      undefined,
      "data:image/png;base64,previewdata",
      GENERATED_MAP_PLACEHOLDER_URL,
    );
    expect(candidates).toEqual([
      "data:image/png;base64,previewdata",
      GENERATED_MAP_PLACEHOLDER_URL,
    ]);
  });

  it("replaces the deleted SVG placeholder when an older replay payload still references it", () => {
    const candidates = mapThumbnailCandidates(
      [],
      "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko",
      false,
      undefined,
      undefined,
      "/generated-map.svg",
    );
    expect(candidates).toEqual([GENERATED_MAP_PLACEHOLDER_URL]);
  });

  it("still finds the preview of an old vault map whose folder has spaces in it", () => {
    // `Phenom Spartiate v2` predates versioned folders. Without its vault
    // record, the folder-built URL is the only art there is (#385).
    expect(mapThumbnailCandidates([], "Phenom Spartiate v2")).toContain(
      "https://content.faforever.com/maps/previews/small/phenom%20spartiate%20v2.png",
    );
  });

  it("can prefer the clean canonical preview over stale vault artwork", () => {
    const staleVaultMap = {
      folderName: "scmp_009",
      displayName: "Seton's Clutch",
      thumbnailUrl: "https://content.faforever.com/maps/previews/small/scmp_009.png",
      thumbnailUrlLarge: "https://content.faforever.com/maps/previews/large/scmp_009.png",
    } as VaultMap;

    const candidates = mapThumbnailCandidates(
      [staleVaultMap],
      "scmp_009",
      false,
      undefined,
      undefined,
      undefined,
      true,
    );

    expect(candidates[0]).toBe("https://content.faforever.com/maps/previews/small/scmp_009.png");
    expect(candidates).not.toContain(staleVaultMap.thumbnailUrlLarge);
  });

  it("answers for one map when the vault holds a record over a base-game folder", () => {
    // A vault record whose folder collides with a base-game map, describing
    // something else entirely. The Play tab used to take the name from the
    // built-in catalogue and the size and the picture from this, which is how
    // a lobby on The Ditch came to be announced as 20 x 10 km with a picture
    // of another map.
    const colliding = {
      folderName: "scmp_040",
      displayName: "Somebody's Remake",
      width: 1024,
      height: 512,
      thumbnailUrl: "https://example.invalid/remake-small.png",
      thumbnailUrlLarge: "https://example.invalid/remake-large.png",
    } as VaultMap;

    expect(mapPresentation([colliding], "scmp_040").displayName).toBe("The Ditch");
    expect(mapSize([colliding], "scmp_040")?.compact).toBe("20 km");
    expect(mapThumbnailCandidates([colliding], "scmp_040")[0]).toBe(
      "https://content.faforever.com/maps/previews/small/scmp_040.png",
    );
  });

  it("carries the sizes the shipped maps actually have", () => {
    // Read out of each map's `_scenario.lua` in a Forged Alliance install
    // (issue 360). Thirteen rows had been wrong, and a wrong catalogue is
    // worse than no catalogue, because it is the source the vault record is
    // deliberately overruled in favour of.
    const of = (folder: string) => OFFICIAL_BASE_MAPS.find((map) => map.folderName === folder);

    // The one the bug was reported on: 1024 units square, not 512.
    expect(of("scmp_040")).toMatchObject({ maxPlayers: 6, width: 1024, height: 1024 });
    // The Forged Alliance rows had slipped out of step with their maps: the
    // smallest map in the game carried the largest map's numbers and back.
    expect(of("x1mp_001")).toMatchObject({ maxPlayers: 2, width: 256, height: 256 });
    expect(of("x1mp_012")).toMatchObject({ maxPlayers: 8, width: 4096, height: 4096 });
    expect(mapSize([], "x1mp_012")?.compact).toBe("80 km");
    // Untouched rows stay as they were.
    expect(of("scmp_009")).toMatchObject({ maxPlayers: 8, width: 1024, height: 1024 });
  });

  it("does not lead a large request with a caller's small thumbnail", () => {
    // A replay listing carries `mapVersion.thumbnailUrlSmall`. Leading with it
    // for a large request is why the enlarged replay preview was a 256 px
    // picture blown up to nine hundred. It stays in the list as the last
    // fallback, for a map nothing else has art for.
    const small = "https://content.faforever.com/maps/previews/small/scmp_009.png";
    const large = mapThumbnailCandidates([], "scmp_009", true, undefined, undefined, small);

    expect(large[0]).toBe("https://content.faforever.com/maps/previews/large/scmp_009.png");
    expect(large).toContain(small);
    expect(mapThumbnailCandidates([], "scmp_009", false, undefined, undefined, small)[0]).toBe(small);
  });

  it("formats generated map presentation using Neroxis Map Generator as displayName", () => {
    const presentation = mapPresentation(
      [],
      "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko",
    );
    expect(presentation.displayName).toBe("Neroxis Map Generator");
    expect(presentation.thumbnailUrl).toBe(GENERATED_MAP_PLACEHOLDER_URL);
  });

  it("extracts generated map seed accurately and avoids generic labels", () => {
    expect(
      extractGeneratedMapSeed(
        "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko",
      ),
    ).toBe("ybufyzg64pai2_aqfqeai_aaaaaadkqocko");
    expect(
      extractGeneratedMapSeed("neroxis_map_generator_1.7.7_abcdef"),
    ).toBe("abcdef");
    expect(extractGeneratedMapSeed("Neroxis Map Generator")).toBeUndefined();
    expect(extractGeneratedMapSeed("neroxis_map_generator")).toBeUndefined();
    expect(extractGeneratedMapSeed("Seton's Clutch")).toBeUndefined();
  });

  it("uses a matching local technical map name for generated replay previews", () => {
    const technicalName = "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai_aaaaaadkqocko";
    expect(effectiveReplayMapName("Neroxis Map Generator", technicalName)).toBe(technicalName);
    expect(effectiveReplayMapName("Seton's Clutch", "scmp_009")).toBe("Seton's Clutch");
    expect(effectiveReplayMapName("Neroxis Map Generator", null)).toBe("Neroxis Map Generator");
  });
});

describe("mapSize", () => {
  it("says a square map once", () => {
    // 512 generator units is the 10 km map everybody knows by that number.
    // "10 × 10 km" spends a tile's whole corner repeating itself.
    expect(mapSizeOf(512, 512)).toEqual({ full: "10 × 10 km", compact: "10 km" });
    expect(mapSizeOf(256, 256)?.compact).toBe("5 km");
    expect(mapSizeOf(1024, 1024)?.compact).toBe("20 km");
  });

  it("spells out a map that is not square", () => {
    expect(mapSizeOf(512, 256)).toEqual({ full: "10 × 5 km", compact: "10 × 5 km" });
  });

  it("keeps the quarter kilometres the generator actually produces", () => {
    // The generator steps in 64 units, which is 1.25 km. Rounding to whole
    // kilometres announced a 17.5 km map as 18 -- a size no map has -- and the
    // two smallest as 1 km and 3 km.
    expect(mapSizeOf(896, 896)?.compact).toBe("17.5 km");
    expect(mapSizeOf(320, 320)?.compact).toBe("6.25 km");
    expect(mapSizeOf(64, 64)?.compact).toBe("1.25 km");
    expect(mapSizeOf(128, 128)?.compact).toBe("2.5 km");
    // And a whole number stays whole: no "20.00 km" anywhere.
    expect(mapSizeOf(2048, 2048)?.compact).toBe("40 km");
  });

  it("has nothing to say about a size of zero", () => {
    // Which is what an absent width looks like once it crosses the wire.
    expect(mapSizeOf(0, 512)).toBeNull();
    expect(mapSizeOf(512, 0)).toBeNull();
  });

  it("reads the vault first", () => {
    const vaultMap = {
      folderName: "koprulu_sector.v0003",
      displayName: "Koprulu Sector",
      width: 1024,
      height: 1024,
    } as VaultMap;

    expect(mapSize([vaultMap], "koprulu_sector.v0003")?.compact).toBe("20 km");
  });

  it("falls back to the built-in table for a base-game map", () => {
    // Base-game maps are not vault records, so a vault lookup never finds
    // them, and they are exactly the maps most people are hosting.
    expect(mapSize([], "scmp_009")?.compact).toBe("20 km");
    expect(mapSize([], "scmp_012")?.compact).toBe("5 km");
    expect(mapSize([], "scmp_007")?.compact).toBe("10 km");
  });

  it("takes a generated map's size from its decoded name", () => {
    const generated = "neroxis_map_generator_1.21.2_ybufyzg64pai2_aqfqeai";
    expect(mapSize([], generated)).toBeNull();
    expect(mapSize([], generated, 512)?.compact).toBe("10 km");
    const padded = { folderName: generated, displayName: generated, width: 1024, height: 1024 };
    expect(mapSize([], generated, 832, padded)?.full).toBe("16.25 × 16.25 km");
  });

  it("uses the starting area for an installed map and rejects invalid rectangles", () => {
    const map = {
      folderName: "dualgap_adaptive.v0014", displayName: "DualGap Adaptive",
      width: 1024, height: 1024, playableBounds: { x0: 0, z0: 201, x1: 1024, z1: 831 },
    };
    expect(mapSize([], map.folderName, undefined, map)?.full).toBe("20 × 12.3 km");
    map.playableBounds.z1 = 1200;
    expect(mapSize([], map.folderName, undefined, map)?.full).toBe("20 × 20 km");
  });

  it("says nothing rather than guessing", () => {
    // A badge reading 10 km because that is the common size would be worse
    // than no badge: it is the number somebody is deciding on.
    expect(mapSize([], "some_custom_map_nobody_has")).toBeNull();
  });
});

describe("findVaultMapByFolder", () => {
  it("finds the record of an installed older version through its base name", () => {
    // The catalogue holds each map's latest version only. An exact match
    // missed every older version on disk, and the installed list then called
    // a ranked map "Unranked" (#416).
    const latest = { folderName: "lena_river.v0009", displayName: "Lena river", ranked: true } as VaultMap;
    expect(findVaultMapByFolder([latest], "lena_river.v0008")).toBe(latest);
    expect(findVaultMapByFolder([latest], "Lena_River.v0009")).toBe(latest);
  });

  it("does not fall through to a title match", () => {
    const record = { folderName: "lena_river.v0009", displayName: "Lena river" } as VaultMap;
    expect(findVaultMapByFolder([record], "Lena river")).toBeUndefined();
  });
});

describe("a base-game map's picture from the original game", () => {
  const ORIGINAL_GAME = "http://official-map.localhost/scmp_009";
  const SERVICE_SMALL = "https://content.faforever.com/maps/previews/small/scmp_009.png";
  const SERVICE_LARGE = "https://content.faforever.com/maps/previews/large/scmp_009.png";

  beforeEach(() => {
    shell.inside = true;
  });
  afterEach(() => {
    shell.inside = false;
  });

  it("leads a thumbnail, with the preview service's small art behind it", () => {
    const candidates = mapThumbnailCandidates([], "scmp_009");
    expect(candidates.slice(0, 2)).toEqual([ORIGINAL_GAME, SERVICE_SMALL]);
    // Found by its title and its upper-case folder alike.
    expect(mapThumbnailCandidates([], "Seton's Clutch")[0]).toBe(ORIGINAL_GAME);
    expect(mapThumbnailCandidates([], "SCMP_009")[0]).toBe(ORIGINAL_GAME);
    expect(mapPresentation([], "scmp_009").thumbnailUrl).toBe(ORIGINAL_GAME);
  });

  it("leads even a caller's own small thumbnail and the canonical preference", () => {
    expect(mapThumbnailCandidates([], "scmp_009", false, undefined, undefined, SERVICE_SMALL)[0]).toBe(ORIGINAL_GAME);
    expect(mapThumbnailCandidates([], "scmp_009", false, undefined, undefined, undefined, true)[0]).toBe(ORIGINAL_GAME);
  });

  it("is not asked for at detail size, where the service's art carries the markers", () => {
    const candidates = mapThumbnailCandidates([], "scmp_009", true);
    expect(candidates[0]).toBe(SERVICE_LARGE);
    expect(candidates).not.toContain(ORIGINAL_GAME);
  });

  it("is not asked for a vault map, nor for a vault version of a base-game folder name", () => {
    expect(mapThumbnailCandidates([], "setons_clutch.v0002").some((url) => url.includes("official-map"))).toBe(false);
    expect(mapThumbnailCandidates([], "x1mp_013").some((url) => url.includes("official-map"))).toBe(false);
  });

  it("keeps its own http address when a caller hands it back", () => {
    // A live replay row passes the presentation's first picture back in as
    // its own. It must stay the shell's address, once, not become an https
    // one that resolves nowhere.
    const candidates = mapThumbnailCandidates([], "scmp_009", false, undefined, undefined, ORIGINAL_GAME);
    expect(candidates.filter((url) => url.includes("official-map"))).toEqual([ORIGINAL_GAME]);
    expect(candidates).toContain(SERVICE_SMALL);
  });

  it("is left out outside the desktop shell", () => {
    shell.inside = false;
    expect(mapThumbnailCandidates([], "scmp_009")[0]).toBe(SERVICE_SMALL);
  });
});

describe("playableBoundsFor", () => {
  it("resolves normalized playable bounds and clip-path for restricted official maps", () => {
    const isis = playableBoundsFor("scmp_015", []);
    expect(isis).toEqual([4 / 512, 120 / 512, 508 / 512, 396 / 512]);
    expect(playableBoundsFor("SCMP_015", [])).toBe(isis);
    expect(playableBoundsFor("Fields Of Isis", [])).toBe(isis);
    expect(playableBoundsClipPath(isis)).toBe("inset(23.4375% 0.78125% 22.65625% 0.78125%)");

    const winterDuel = playableBoundsFor("scmp_013", []);
    expect(winterDuel).toEqual([4 / 256, 56 / 256, 252 / 256, 200 / 256]);
    expect(playableBoundsFor("Winter Duel", [])).toBe(winterDuel);
    expect(playableBoundsClipPath(winterDuel)).toBe("inset(21.875% 1.5625% 21.875% 1.5625%)");
  });

  it("resolves installed custom map bounds case-insensitively and returns null for unbounded maps", () => {
    const installed: InstalledMap[] = [
      {
        folderName: "Narrow_Canyon.v0002",
        displayName: "Narrow Canyon",
        width: 512,
        height: 512,
        playableBounds: { x0: 0, z0: 128, x1: 512, z1: 384 },
      },
      {
        folderName: "open_plain.v0001",
        displayName: "Open Plain",
        width: 512,
        height: 512,
        playableBounds: null,
      },
    ];

    const canyon = playableBoundsFor("narrow_canyon.v0002", installed);
    expect(canyon).toEqual([0, 0.25, 1, 0.75]);
    expect(playableBoundsFor("NARROW_CANYON", installed)).toBe(canyon);
    expect(playableBoundsClipPath(canyon)).toBe("inset(25% 0% 25% 0%)");

    expect(playableBoundsFor("scmp_009", installed)).toBeNull();
    expect(playableBoundsFor("open_plain.v0001", installed)).toBeNull();
    expect(playableBoundsClipPath(null)).toBeUndefined();
  });

  it("places a map that is not square inside the letterboxed square of its preview", () => {
    const installed: InstalledMap[] = [
      {
        folderName: "wide.v0001",
        displayName: "Wide",
        width: 1024,
        height: 512,
        playableBounds: { x0: 0, z0: 128, x1: 1024, z1: 384 },
      },
      {
        folderName: "tall.v0001",
        displayName: "Tall",
        width: 512,
        height: 1024,
        playableBounds: { x0: 128, z0: 0, x1: 384, z1: 1024 },
      },
    ];

    // The preview draws a 1024 by 512 map across the middle half of its rows.
    expect(playableBoundsFor("wide.v0001", installed)).toEqual([0, 0.375, 1, 0.625]);
    // And a 512 by 1024 one across the middle half of its columns.
    expect(playableBoundsFor("tall.v0001", installed)).toEqual([0.375, 0, 0.625, 1]);
  });

  it("prefers the newest installed version for unversioned lookups and avoids inheriting bounds across explicit versions", () => {
    const installed: InstalledMap[] = [
      {
        folderName: "reworked.v0001",
        displayName: "Reworked",
        width: 512,
        height: 512,
        playableBounds: { x0: 0, z0: 128, x1: 512, z1: 384 },
      },
      {
        folderName: "reworked.v0002",
        displayName: "Reworked",
        width: 512,
        height: 512,
        playableBounds: null,
      },
      {
        folderName: "updated.v0001",
        displayName: "Updated",
        width: 512,
        height: 512,
        playableBounds: { x0: 0, z0: 128, x1: 512, z1: 384 },
      },
      {
        folderName: "updated.v0002",
        displayName: "Updated",
        width: 512,
        height: 512,
        playableBounds: { x0: 64, z0: 64, x1: 448, z1: 448 },
      },
      {
        folderName: "only_old.v0001",
        displayName: "Only Old",
        width: 512,
        height: 512,
        playableBounds: { x0: 0, z0: 128, x1: 512, z1: 384 },
      },
    ];

    expect(playableBoundsFor("reworked", installed)).toBeNull();
    expect(playableBoundsFor("reworked.v0001", installed)).toEqual([0, 0.25, 1, 0.75]);
    expect(playableBoundsFor("updated", installed)).toEqual([64 / 512, 64 / 512, 448 / 512, 448 / 512]);
    expect(playableBoundsFor("only_old.v0003", installed)).toBeNull();
    expect(playableBoundsFor("only_old", installed)).toEqual([0, 0.25, 1, 0.75]);
  });
});
