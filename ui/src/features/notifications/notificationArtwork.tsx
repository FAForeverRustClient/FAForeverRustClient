import type { AppState, ClientNotification } from "../../ipc/bindings";
import { mapPresentation, playableBoundsFor, playableBoundsImgProps } from "../../shared/mapPresentation";
import type { NormalizedBounds } from "../../shared/playableBounds";
import { PlayableBoundsImage } from "../../shared/components/PlayableBoundsImage";
import { regional } from "../../shared/region";
import { isOfficialMapPreviewUrl } from "../../ipc/native";

function notificationMapName(item: ClientNotification, state: AppState): string | undefined {
  const action = item.action;
  if (action?.type === "openGame") {
    return state.lobby.games.find((g) => g.id === action.payload.gameId)?.map;
  }
  if (action?.type === "watchLive" || action?.type === "watchLiveWhenReady") {
    return action.payload.target.map;
  }
  return undefined;
}

function sanitizeArtworkUrl(image: string | undefined): string | null {
  if (!image) return null;
  if (image.startsWith("/assets/") && !image.includes("\\")) return image;
  try {
    // Here and not at the picture: the desktop card is drawn by a window without this one's state.
    const url = new URL(regional(image));
    return url.protocol === "https:" && !url.username && !url.password ? url.href : null;
  } catch { return null; }
}

/**
 * Use the same already-announced avatar/map artwork as the regular lists, and
 * the playable bounds a map's picture is clipped to.
 */
export function notificationArtwork(
  item: ClientNotification,
  state: AppState,
): { url: string | null; bounds: NormalizedBounds | null } {
  const action = item.action;
  if (action?.type === "openChat") {
    const image = state.social.players.find(
      (p) => p.login.toLowerCase() === action.payload.channel.toLowerCase(),
    )?.avatarUrl;
    return { url: sanitizeArtworkUrl(image), bounds: null };
  }
  const map = notificationMapName(item, state);
  if (!map) return { url: null, bounds: null };
  // Past the shell's own picture of a base-game map (`official-map`), which
  // leads a tile's candidates but is not a picture this passes on: the
  // preview service's art for the same map follows it.
  const image = mapPresentation(state.maps.vault, map, state.coop.missions).thumbnailUrls.find(
    (url) => !isOfficialMapPreviewUrl(url),
  );
  const url = sanitizeArtworkUrl(image);
  return { url, bounds: url ? playableBoundsFor(map, state.maps.installed) : null };
}

export function NotificationArtwork({ url, bounds = null }: { url: string | null; bounds?: NormalizedBounds | null }) {
  return url ? (
    <PlayableBoundsImage
      className="notification-artwork"
      src={url}
      clip={playableBoundsImgProps(url, bounds)}
      alt=""
      decoding="async"
      draggable={false}
      whenBroken="remove"
    />
  ) : null;
}
