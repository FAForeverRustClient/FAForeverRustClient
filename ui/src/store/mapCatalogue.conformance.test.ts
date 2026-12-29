import { describe, expect, it } from "vitest";
import helpers from "./__fixtures__/reducer-conformance-helpers.json";
import { mapDownloadUrl, mapThumbnailUrl } from "../shared/mapCatalogue";

describe("map catalogue URL conformance with Rust", () => {
  for (const testCase of helpers.mapCatalogueUrls) {
    it(testCase.name, () => {
      expect(mapThumbnailUrl(testCase.input)).toBe(testCase.expected.thumbnailUrl);
      expect(mapThumbnailUrl(testCase.input, true)).toBe(testCase.expected.thumbnailUrlLarge);
      expect(mapDownloadUrl(testCase.input)).toBe(testCase.expected.downloadUrl);
    });
  }
});
