// The picture a tournament map is drawn with.
//
// `tourneyMapImage` (a pinned rule, so pure) knows two sources: the
// organiser's own upload and FAF's vault. A generated map is in neither: its
// name, `neroxis_map_generator_<version>_<seed>_<options>`, names a map that
// only exists once somebody generates it, so every one of them read "No
// picture" while the Play tab, the replays and the lobby show the generator's
// own art for the same name. This adds what they do: the preview rendered when
// this client generated the map, else the generator's placeholder.

import type { TourneyMap, MapSummary } from "../../ipc/bindings";
import { useAppStore } from "../../store/store";
import type { PreviewableMap } from "../../shared/components/MapPreview";
import { isMapPreviewUrl, mapNameFromPreviewUrl } from "../../shared/mapCatalogue";
import {
  GENERATED_MAP_PLACEHOLDER_URL,
  extractGeneratedMapSeed,
  isGeneratedMap,
  isGeneratedMapPlaceholderUrl,
  mapThumbnailCandidates,
  playableBoundsFor,
  playableBoundsImgProps,
} from "../../shared/mapPresentation";
import type { PlayableBoundsImgProps } from "../../shared/playableBounds";
import { matchVaultMap, tourneyCustomMapImage, tourneyMapImage } from "../../shared/rules/tourneyRules";

export type TourneyMapArt = {
  /** Resolved picture URL, or `""` when none is available (or masked). */
  url: string;
  /** Playable-bounds clipping and clipboard props for `<img>`. */
  imgProps: PlayableBoundsImgProps;
  /** Ready-to-pass `MapPreviewDialog` map descriptor. */
  dialogMap: PreviewableMap;
  /** Matched vault entry when available (reused by callers for display name/size). */
  vaultMap: MapSummary | null;
};

/** The map's picture, or "" when there is none to show. */
export function tourneyMapPicture(map: TourneyMap, assetBase: string, vault: MapSummary[]): string {
  const picture = tourneyMapImage(map, assetBase, vault);
  if (picture !== "" || !isGeneratedMap(map.name)) return picture;
  return mapThumbnailCandidates(vault, map.name)[0] ?? GENERATED_MAP_PLACEHOLDER_URL;
}

const EMPTY_TOURNEY_MAP_ART: TourneyMapArt = {
  url: "",
  imgProps: {},
  dialogMap: { folderName: "", displayName: "" },
  vaultMap: null,
};

/**
 * Subscribe once and resolve a tournament map's picture, matched vault record,
 * playable-bounds `<img>` props, and enlarged-dialog props in a single pass.
 * Organiser-uploaded custom images skip playable-bounds clipping so cropped or
 * annotated pictures are never sliced.
 */
export function useTourneyMapArt(vault: MapSummary[], assetBase: string) {
  const installed = useAppStore((s) => s.state.maps.installed);
  return (map: TourneyMap | undefined): TourneyMapArt => {
    if (!map) return EMPTY_TOURNEY_MAP_ART;
    const vaultMap = matchVaultMap(map, vault);
    const url = map.masked ? "" : tourneyMapPicture(map, assetBase, vault);
    // Custom when the picture shown is the organiser's own upload, whichever
    // source `tourneyMapImage` let win; a copy of FAF's own preview is no
    // custom picture.
    const hasCustomImage =
      url !== "" && url === tourneyCustomMapImage(map, assetBase) && !isMapPreviewUrl(url);
    const folderName = vaultMap?.folderName ?? (hasCustomImage ? "" : (mapNameFromPreviewUrl(url) ?? ""));
    const imgProps =
      !url || hasCustomImage
        ? {}
        : playableBoundsImgProps(url, playableBoundsFor(folderName || map.name, installed));
    return {
      url,
      imgProps,
      vaultMap,
      dialogMap: {
        folderName,
        displayName: map.name,
        thumbnailUrlLarge: url,
        clipPlayableBounds: !hasCustomImage,
      },
    };
  };
}

/**
 * Whether a picture is worth opening at full size. The generator's placeholder
 * is the same picture for every generated map, so enlarging it shows nothing
 * about the map.
 */
export function canEnlargeMapPicture(picture: string): boolean {
  return picture !== "" && !isGeneratedMapPlaceholderUrl(picture);
}

/**
 * A generated map's name taken apart for a tile's foot: the generator version
 * and the seed with its options, or `null` for any other map.
 *
 * The whole name is `neroxis_map_generator_<version>_<seed>_<options>`, and
 * a tile has room for about twenty of its characters: cut from the end, every
 * generated map read "neroxis_map_generator_1…", the same for all of them.
 * The seed is the part that tells them apart, so it is what the foot shows.
 */
export function generatedMapParts(name: string): { version: string; seed: string } | null {
  if (!isGeneratedMap(name)) return null;
  const seed = extractGeneratedMapSeed(name);
  if (seed === undefined) return null;
  const version = name.trim().match(/^neroxis[_\s]+map[_\s]+generator[_\s]+([0-9.]+(?:-pre\d+)?)[_\s]/i)?.[1] ?? "";
  return { version, seed };
}
