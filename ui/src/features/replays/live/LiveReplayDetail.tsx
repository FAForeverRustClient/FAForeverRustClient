// A running game, opened out of the live grid.
//
// The vault's panel next door (`ReplayDetailPanel`) is not reusable for this
// and should not be: half of what it does is about a *file* - download it,
// read its header, look up its rating changes, show its review - and a game
// still being played has no file. What it has is a lineup, a map, and a way in.
//
// So this borrows the layout and every class name from that panel (the hero
// with the map behind it, the whole preview, the title and Watch, then the
// facts, then the lineup under its team headings), which is what makes the two
// read as one tab, and shows only the facts a live game actually carries. A fact with no value is left out rather than printed as
// "unknown": there is no game length yet, and saying so in eight places is
// noise rather than information.
//
// One thing it does ask the vault for: the lineup. The lobby's `game_info`
// carries team numbers and logins and nothing else - no faction, no rating -
// but the API's `game` row is written when the match *launches*, not when it
// ends, so a running game already has one, with `playerStats` in it. The same
// one-id lookup the local library uses (`lookUpOnline`) answers it, and the
// panel simply shows the richer lineup when it arrives. If the API has nothing
// to say, the lobby's names stay on screen and nothing is lost.

import { useEffect, useState } from "react";
import type { Game, LiveReplayTracking } from "../../../ipc/bindings";
import { Button } from "../../../design-system/Button";
import { Icon } from "../../../design-system/Icon";
import { Modal } from "../../../design-system/Modal";
import { ipc } from "../../../ipc/client";
import { isGeneratedMap, mapPresentation, mapSize } from "../../../shared/mapPresentation";
import { useAppStore } from "../../../store/store";
import { useNamedMapGeneration } from "../../../shared/hooks/useNamedMapGeneration";
import { useClipboardCopy } from "../../../shared/hooks/useClipboardCopy";
import { useForegroundInterval } from "../../../shared/hooks/useForegroundInterval";
import { ReplayMapThumb } from "../ReplayCard";
import { MapPreviewFrame } from "../../../shared/components/MapPreviewZoom";
import { GeneratorFailure } from "../../../shared/components/GeneratorFailure";
import { isObserverTeam, playerCount, ReplayDetailRoster, type KnownAvatar } from "../ReplayRoster";
import type { PlayerMenuOpener } from "../../../shared/hooks/usePlayerMenu";
import { liveReplayTeams, useLiveRatings } from "./LiveReplayCards";
import { LiveWatchButton } from "./LiveReplayRow";
import { gameStartedAt, liveLineupCount, prettyGameType, replayDelayRemaining } from "../../../shared/liveReplayModel";
import { hourCycleOptions } from "../../../shared/format/clock";
import { clientIntlTag } from "../../../shared/format/dates";
import { formatRelativeDuration, zeroMinutes } from "../../../shared/format/durations";
import { useTranslation } from "../../../i18n/useTranslation";
import { boundsText } from "../../../shared/ratingBounds";

export function LiveReplayDetail({
  game,
  busy,
  tracking,
  waitSeconds,
  onPlayerMenu,
  onClose,
}: {
  game: Game;
  busy: boolean;
  tracking: LiveReplayTracking | null;
  waitSeconds: number;
  /** Opens the chat player menu on a name in the lineup. */
  onPlayerMenu: PlayerMenuOpener;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const vault = useAppStore((state) => state.state.maps.vault);
  const missions = useAppStore((state) => state.state.coop.missions);
  const socialPlayers = useAppStore((state) => state.state.social.players);
  const lookup = useAppStore((state) => state.state.replays.onlineLookups?.[game.id]);
  const mapGen = useNamedMapGeneration(game.map);
  const [copiedId, copyReplayId] = useClipboardCopy(String(game.id));
  const [copiedMapName, copyMapName] = useClipboardCopy(game.map);
  /// Whether the map preview has been opened out of the head.
  const [enlarged, setEnlarged] = useState(false);

  // Asked once per game, and only while a panel is open: a request per card in
  // the grid would be a request per refresh of a list that refreshes itself.
  useEffect(() => {
    if (lookup) return;
    ipc.send({ kind: "Replays", command: { type: "lookUpOnline", payload: { uid: game.id } } });
  }, [game.id, lookup]);

  // A generated map's size is in its name, and decoding the name is one
  // command for the one game this panel shows, as the lobby's own panel does.
  const isGenerated = isGeneratedMap(game.map);
  const decoded = useAppStore((state) => state.state.mapGenerator.decoded?.[game.map]);
  useEffect(() => {
    if (!isGenerated || decoded) return;
    ipc.send({
      kind: "MapGenerator",
      command: { type: "decodeNames", payload: { mapNames: [game.map] } },
    });
  }, [isGenerated, decoded, game.map]);
  const size = mapSize(vault, game.map, decoded?.mapSize);

  const presentation = mapPresentation(vault, game.map, missions);
  const mapLabel = presentation.displayName || game.map;
  const title = game.title || mapLabel;
  // The vault's lineup when it has one, the lobby's otherwise. The API knows
  // factions; the lobby knows who is in the game and how they are rated. They
  // are the same lineup, recorded at the same moment.
  const vaultTeams = lookup?.type === "found" ? lookup.payload.teams : [];
  const teams = useLiveRatings(game, vaultTeams.length > 0 ? vaultTeams : liveReplayTeams(game));
  const competingTeams = teams.filter((team) => !isObserverTeam(team.team)).length;
  const lineupCount = playerCount(teams);
  const players = t("replays.detail.playerCount", { count: lineupCount });
  const lineupSummary = lineupCount === 0
    ? t("replays.live.lineup")
    : competingTeams > 1
      ? t("replays.detail.teamSummary", { teams: competingTeams, players })
      : players;
  const simMods = Object.values(game.simMods);
  const [now, setNow] = useState(() => Date.now());
  const started = gameStartedAt(game);
  const liveWait = started ? Math.min(replayDelayRemaining(game, now), waitSeconds) : waitSeconds;
  // Keep ticking while this detail modal is visible even if another game or
  // replay is running, so its countdown and Watch transition stay current.
  useForegroundInterval(() => setNow(Date.now()), liveWait > 0 ? 1_000 : 60_000, started !== null, true);

  // The directory's avatars, keyed the way the roster asks for them. The lobby
  // sends no avatar with a game, so this is the only place one can come from.
  const avatarByLogin = new Map<string, KnownAvatar>();
  for (const profile of socialPlayers) {
    if (profile.avatarUrl) {
      avatarByLogin.set(profile.login.toLocaleLowerCase(), { url: profile.avatarUrl, tooltip: profile.avatarTooltip ?? "" });
    }
  }

  // Only the facts this game has. A running game has no duration, no review
  // and no result, and a column of "unknown" is not a description of it.
  const facts: Array<{ label: string; value: string }> = [];
  if (started) {
    facts.push({
      label: t("replays.detail.time"),
      value: started.toLocaleTimeString(clientIntlTag(), { hour: "2-digit", minute: "2-digit", ...hourCycleOptions() }),
    });
    facts.push({
      label: t("replays.live.runningFor"),
      value: formatRelativeDuration(
        Math.max(0, (now - started.getTime()) / 1000),
        { nowLabel: zeroMinutes() },
      ),
    });
  }
  facts.push({
    label: t("replays.detail.players"),
    value: `${liveLineupCount(game)} / ${game.maxPlayers}`,
  });
  if (game.averageRating > 0) {
    facts.push({
      label: t("replays.detail.avgRating"),
      value: String(game.averageRating),
    });
  }
  facts.push({
    label: t("replays.detail.featuredMod"),
    value: game.modName || "faf",
  });
  facts.push({
    label: t("replays.live.gameType"),
    value: prettyGameType(game.gameType),
  });
  facts.push({
    label: t("replays.column.host"),
    value: game.host,
  });
  // Who may join, which only the table's expanded row used to say.
  facts.push({
    label: t("lobby.details.visibility"),
    value: [
      t(game.visibility === "friends"
        ? "lobby.host.visibility.friends"
        : "lobby.host.visibility.public"),
      game.passwordProtected ? t("lobby.host.passwordProtected") : "",
    ].filter(Boolean).join(" \u00b7 "),
  });
  // Only where the host set one, worded the way the Play tab words the same
  // pair, open ends included.
  const range = boundsText(game.ratingMin, game.ratingMax);
  if (range !== null) {
    facts.push({
      label: t("lobby.details.ratingRange"),
      value: game.enforceRatingRange ? `${range} \u00b7 ${t("replays.live.ratingEnforced")}` : range,
    });
  }
  // Left out, like every other fact here, when nothing knows it (#327).
  if (size) {
    facts.push({
      label: t("replays.filters.mapSize"),
      value: size.compact,
    });
  }

  return (
    <Modal
      className="replay-detail-modal replay-detail-modal-wide"
      ariaLabel={t("replays.detail.aria", { name: title })}
      onClose={onClose}
    >
      {/* The vault panel's hero: the map dimmed behind everything, and in
          front of it the whole preview, what the game is, and the way in. */}
      <header className="replay-detail-hero">
        <div className="replay-detail-hero-backdrop" aria-hidden>
          <ReplayMapThumb
            url=""
            mapName={game.map}
            className="replay-detail-hero-image"
            emptyClassName="replay-detail-hero-image-empty"
            iconSize={16}
            large
            clipPlayableBounds={false}
          />
        </div>
        {/* The same preview the vault's panel has, and the same way in:
            press it and the map opens in the zoom frame the Maps and Play
            tabs use. A live game is the one where the map matters most. */}
        <div className="replay-detail-thumb-frame">
          <button
            type="button"
            className="replay-detail-thumb-open"
            onClick={() => setEnlarged(true)}
            title={t("maps.preview.enlarge", { name: mapLabel })}
            aria-label={t("maps.preview.enlarge", { name: mapLabel })}
          >
            <ReplayMapThumb
              url=""
              mapName={game.map}
              className="replay-detail-thumb"
              emptyClassName="replay-detail-thumb-empty"
              iconSize={40}
              large
            />
            <span className="replay-detail-thumb-zoom" aria-hidden>
              <Icon name="search" size={14} />
            </span>
          </button>
          {/* In the thumbnail's corner, as next door and in the live list. */}
          {(mapGen.canGenerate || mapGen.isGenerating) && (
            <button
              type="button"
              className="replay-detail-thumb-generate"
              disabled={mapGen.isGenerating}
              onClick={mapGen.generate}
              title={mapGen.generateLabel}
              aria-label={mapGen.generateLabel}
            >
              <Icon
                name={mapGen.isGenerating ? "refresh" : "plus"}
                size={14}
                className={mapGen.isGenerating ? "spin" : undefined}
              />
            </button>
          )}
        </div>

        <div className="replay-detail-headtext">
          <div className="replay-detail-eyebrow">
            <span className="replay-detail-id">#{game.id}</span>
            <button
              type="button"
              className="replay-card-icon-btn"
              aria-label={t(copiedId ? "replays.detail.idCopied" : "replays.detail.copyId")}
              title={t(copiedId ? "replays.detail.idCopied" : "replays.detail.copyId")}
              onClick={() => ipc.run(copyReplayId())}
            >
              <Icon name={copiedId ? "check" : "copy"} size={13} />
            </button>
          </div>
          <h2 title={title}>{title}</h2>
          <div className="replay-detail-map">
            <Icon name="maps" size={15} />
            <span className="replay-detail-map-name">{mapLabel}</span>
            {/* A generated map's whole name, copied rather than printed. */}
            {isGenerated && (
              <button
                type="button"
                className="replay-card-icon-btn"
                aria-label={t(copiedMapName ? "lobby.browser.mapNameCopied" : "lobby.browser.copyMapName")}
                title={copiedMapName
                  ? t("lobby.browser.mapNameCopied")
                  : `${t("lobby.browser.copyMapName")}\n${game.map}`}
                onClick={() => ipc.run(copyMapName())}
              >
                <Icon name={copiedMapName ? "check" : "copy"} size={13} />
              </button>
            )}
          </div>
        </div>

        {/* The way in, on the right of the hero where the vault's panel puts
            its own Watch. */}
        <div className="live-replay-detail-actions">
          <LiveWatchButton
            busy={busy}
            game={game}
            tracking={tracking}
            waitSeconds={liveWait}
          />
        </div>
      </header>

      <dl className="replay-detail-facts">
        {facts.map((fact) => (
          <div key={fact.label}>
            <dt>{fact.label}</dt>
            <dd>{fact.value}</dd>
          </div>
        ))}
      </dl>

      {/* No "2 teams, 8 players" heading, as next door: the team headings
          and the facts say it, and the section keeps it as its name. */}
      <section className="replay-detail-lineup" aria-label={lineupSummary}>
        {teams.length > 0 ? (
          // `showResults` off, and not a choice here: nobody has won yet.
          <ReplayDetailRoster
            teams={teams}
            showResults={false}
            avatarByLogin={avatarByLogin}
            onPlayerMenu={onPlayerMenu}
            titlesAbove
          />
        ) : (
          <p className="replay-detail-empty muted">{t("replays.live.lineupUnavailable")}</p>
        )}
      </section>

      {simMods.length > 0 && (
        <section className="replay-detail-sim-mods live-replay-detail-mods">
          <h3 className="replay-more-info-title">
            {t("replays.detail.simMods")}
            <span className="muted replay-more-info-count">({simMods.length})</span>
          </h3>
          <ul className="replay-sim-mod-list">
            {simMods.map((mod) => (
              <li key={mod} className="surface-chip">{mod}</li>
            ))}
          </ul>
        </section>
      )}

      {/* The nested modal owns focus and closes before the live-game panel. */}
      {enlarged && (
        <Modal
          className="replay-preview-overlay"
          ariaLabel={t("maps.preview.enlarge", { name: mapLabel })}
          onClose={() => setEnlarged(false)}
        >
          <MapPreviewFrame
            title={mapLabel}
            folderName={game.map}
            subtitle={title === mapLabel ? undefined : title}
            footer={game.map ? (
              <div className="replay-preview-overlay-name">
                <span>{t("lobby.browser.mapFullName")}</span>
                <code>{game.map}</code>
                <button
                  type="button"
                  className="replay-card-icon-btn"
                  aria-label={t(copiedMapName ? "lobby.browser.mapNameCopied" : "lobby.browser.copyMapName")}
                  title={t(copiedMapName ? "lobby.browser.mapNameCopied" : "lobby.browser.copyMapName")}
                  onClick={() => ipc.run(copyMapName())}
                >
                  <Icon name={copiedMapName ? "check" : "copy"} size={13} />
                </button>
                {(mapGen.canGenerate || mapGen.isGenerating) && (
                  <Button
                    className="replay-preview-overlay-generate"
                    disabled={mapGen.isGenerating}
                    onClick={mapGen.generate}
                  >
                    <Icon
                      name={mapGen.isGenerating ? "refresh" : "plus"}
                      size={13}
                      className={mapGen.isGenerating ? "spin" : undefined}
                    />
                    {mapGen.generateLabel}
                  </Button>
                )}
              </div>
            ) : null}
          >
            <ReplayMapThumb
              url=""
              mapName={game.map}
              className="replay-preview-overlay-image"
              emptyClassName="replay-detail-thumb-empty"
              iconSize={64}
              large
            />
          </MapPreviewFrame>
        </Modal>
      )}
      {mapGen.isGenerating && mapGen.progress && (
        <div className="replay-generation-banner">
          <div className="replay-generation-banner-content">
            <Icon name="refresh" size={14} className="spin replay-generation-spinner" />
            <span className="replay-generation-banner-text">{mapGen.progress.label}</span>
            {mapGen.progress.percent !== null && (
              <span className="replay-generation-banner-pct">{mapGen.progress.percent}%</span>
            )}
          </div>
          {mapGen.progress.percent !== null ? (
            <div className="replay-generation-progress-track">
              <div
                className="replay-generation-progress-fill"
                style={{ transform: `scaleX(${mapGen.progress.percent / 100})` }}
              />
            </div>
          ) : (
            <div className="replay-generation-progress-track indeterminate">
              <div className="replay-generation-progress-fill" />
            </div>
          )}
        </div>
      )}
      {mapGen.status.type === "failed" && (
        <GeneratorFailure
          reason={mapGen.status.payload.reason}
          onRetry={mapGen.canGenerate ? mapGen.generate : undefined}
        />
      )}
    </Modal>
  );
}
