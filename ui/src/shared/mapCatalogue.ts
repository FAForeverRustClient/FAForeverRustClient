import type { MapUrls } from "../ipc/bindings";

/** Full search results, compact catalogue records and installed-map art share these accessors. */
export type MapUrlSource = {
  folderName: string;
  mapId?: number;
  urls?: Partial<MapUrls> | null;
  thumbnailUrl?: string;
  thumbnailUrlLarge?: string;
  downloadUrl?: string;
};

export const MAP_PREVIEW_PREFIX = "https://content.faforever.com/maps/previews/";

/** Whether `url` points at FAF's CDN map heightmap preview service. */
export function isMapPreviewUrl(url: string): boolean {
  return url.toLowerCase().startsWith(MAP_PREVIEW_PREFIX);
}

/** Extract the map folder name from a FAF CDN preview URL, or `null` for any other URL. */
export function mapNameFromPreviewUrl(url: string): string | null {
  if (!isMapPreviewUrl(url)) return null;
  const tail = url.slice(MAP_PREVIEW_PREFIX.length).split(/[?#]/, 1)[0] ?? "";
  const match = /^(?:small|large)\/([^/]+)\.(?:png|jpe?g|webp)$/i.exec(tail);
  if (!match) return null;
  try {
    return decodeURIComponent(match[1]);
  } catch {
    return match[1];
  }
}

/** Compact records omit exactly the URL the API builds from the raw folder. */
export function mapThumbnailUrl(map: MapUrlSource, large = false): string {
  const full = large ? map.thumbnailUrlLarge : map.thumbnailUrl;
  if (full !== undefined) return full;
  if (map.mapId === undefined) return "";
  const override = large ? map.urls?.thumbnailUrlLarge : map.urls?.thumbnailUrl;
  return override ?? `${MAP_PREVIEW_PREFIX}${large ? "large" : "small"}/${map.folderName}.png`;
}

export function mapDownloadUrl(map: MapUrlSource): string {
  if (map.downloadUrl !== undefined) return map.downloadUrl;
  if (map.mapId === undefined) return "";
  return map.urls?.downloadUrl ?? `https://content.faforever.com/maps/${map.folderName}.zip`;
}
