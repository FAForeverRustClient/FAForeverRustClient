// @vitest-environment happy-dom

import { describe, expect, it } from "vitest";
import { render } from "@testing-library/react";
import type { TrainingResource } from "../../ipc/bindings";
import "../../testing/mounted";
import { TrainingArt } from "./TrainingCard";

const ISIS_CDN = "https://content.faforever.com/maps/previews/small/scmp_015.png";
const ISIS_CLIP = "inset(23.4375% 0.78125% 22.65625% 0.78125%)";

function resource(overrides: Partial<TrainingResource>): TrainingResource {
  return {
    id: "test-resource",
    title: "Test Resource",
    summary: "",
    kind: "guide",
    level: null,
    imageUrl: "",
    url: "",
    recordingUrl: "",
    readable: true,
    tutorialId: null,
    lesson: null,
    author: "",
    ratingMin: null,
    ratingMax: null,
    gameModes: [],
    topics: [],
    maps: [],
    factions: [],
    durationMinutes: null,
    related: [],
    approvedBy: "",
    updatedAt: "",
    ...overrides,
  };
}

describe("TrainingArt playable-bounds clipping", () => {
  it("clips FAF CDN map previews for build orders and guides without clipping custom art or hero backdrops", () => {
    const buildOrder = resource({ kind: "buildOrder", maps: ["scmp_015"] });
    const buildFrame = render(<TrainingArt resource={buildOrder} />).container.querySelector(
      ".training-art-image",
    )!;
    expect(buildFrame.classList.contains("playable-bounds-frame")).toBe(true);
    expect(buildFrame.classList.contains("has-playable-bounds")).toBe(true);
    const buildImg = buildFrame.querySelector<HTMLImageElement>("img.playable-bounds-image")!;
    expect(buildImg.getAttribute("src")).toBe(ISIS_CDN);
    expect(buildImg.style.clipPath).toBe(ISIS_CLIP);

    const guideOnMap = resource({ kind: "guide", maps: ["scmp_015"], imageUrl: ISIS_CDN });
    const guideFrame = render(<TrainingArt resource={guideOnMap} />).container.querySelector(
      ".training-art-image",
    )!;
    expect(guideFrame.classList.contains("playable-bounds-frame")).toBe(true);
    expect(guideFrame.classList.contains("has-playable-bounds")).toBe(true);
    const guideImg = guideFrame.querySelector<HTMLImageElement>("img.playable-bounds-image")!;
    expect(guideImg.getAttribute("src")).toBe(ISIS_CDN);
    expect(guideImg.style.clipPath).toBe(ISIS_CLIP);

    const customArtGuide = resource({
      kind: "guide",
      maps: ["scmp_015"],
      imageUrl: "https://example.test/diagram.png",
    });
    const customImg = render(<TrainingArt resource={customArtGuide} />).container.querySelector<HTMLImageElement>(
      ".training-art-image",
    )!;
    expect(customImg.tagName).toBe("IMG");
    expect(customImg.style.clipPath).toBe("");
    expect(customImg.classList.contains("has-playable-bounds")).toBe(false);

    const backdropImg = render(
      <TrainingArt resource={buildOrder} clipPlayableBounds={false} />,
    ).container.querySelector<HTMLImageElement>(".training-art-image")!;
    expect(backdropImg.tagName).toBe("IMG");
    expect(backdropImg.style.clipPath).toBe("");
    expect(backdropImg.classList.contains("has-playable-bounds")).toBe(false);
  });
});
