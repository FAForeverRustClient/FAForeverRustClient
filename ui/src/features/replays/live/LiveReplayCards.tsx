// Live replays as cards, built out of the online vault's card rather than
// beside it.
//
// The first version of this was its own card with its own grid, its own meta
// row and its own team list, and it looked like what it was: a second design
// for the same object, in the same tab, one click from the first. So the
// pieces are the vault's now, class for class: `.replay-grid`, `.replay-card`
// and its two columns, `ReplayMapThumb`, the icon-paired meta grid and
// `ReplayCardRoster`. What differs is only what a live game is: the facts a
// finished replay has and a running one does not (a duration, a review) give
// their places to the ones only a running game has, and the footer carries the
// watch control.
//
// It cannot be `ReplayLibraryCard` itself: that card is one large `<button>`,
// and this one holds a button with a menu behind it, which is not something a
// button may contain.

import { useForegroundInterval } from "../../../shared/hooks/useForegroundInterval";
import { memo, useState } from "react";
import type { Game, LiveReplayTracking, ReplayPlayer, ReplayTeam } from "../../../ipc/bindings";
import { Button } from "../../../design-system/Button";
import { ipc } from "../../../ipc/client";
import { useAppStore } from "../../../store/store";
import { mapPresentation, type MapPresentation } from "../../../shared/mapPresentation";
import { ReplayMapThumb, ReplayMetaFact, ReplayThumbGenerate, replayCardTitle } from "../ReplayCard";
import { ReplayCardRoster } from "../ReplayRoster";
import type { PlayerMenuOpener } from "../../../shared/hooks/usePlayerMenu";
import { liveReplayAgeLabel, LiveWatchButton } from "./LiveReplayRow";
import { liveLineupCount, prettyGameType, replayDelayRemaining } from "../../../shared/liveReplayModel";
import { isCoopGame } from "../../../shared/gameRules";
import { displayedRating, gameLeaderboard } from "../../../shared/playerRatings";
import { findPlayer } from "../../../store/reducer";
import "../online-replays.css";
import { useTranslation } from "../../../i18n/useTranslation";

/**
 * A running game's lineup, in the shape the vault's roster draws.
 *
 * The lobby gives names and nothing else: no faction, no rating, no outcome.
 * All three are optional in `ReplayPlayer` and the roster already draws a
 * player who has none of them, which is why this is a projection rather than a
 * second lineup component. `-1` and `null` are both the observer bucket on the
 * wire, and the roster reads any negative team as observers.
 */
export function liveReplayTeams(game: Game): ReplayTeam[] {
  return Object.entries(game.teams)
    .filter(([, players]) => players.length > 0)
    .map(([team, players]) => ({
      team: Number.parseInt(team, 10) || (team === "null" ? -1 : 0),
      players: players.map((name): ReplayPlayer => ({
        name,
        faction: null,
        rating: null,
        // Both required, and both exactly right for a game still being
        // played: nothing has been scored and nothing has been won yet.
        outcome: "",
        score: null,
      })),
    }))
    .sort((left, right) => left.team - right.team);
}

/**
 * The lineup with the ratings the lobby knows, on the board the game is played
 * for. The vault records them only once the game is over (#920). A co-op
 * mission rates nobody.
 */
export function useLiveRatings(game: Game, teams: ReplayTeam[]): ReplayTeam[] {
  const board = gameLeaderboard(game.ratingType);
  const coop = isCoopGame(game);
  // One string for the whole lineup, so a card redraws when a rating in it
  // changes and not whenever anybody comes online.
  const known = useAppStore((state) => JSON.stringify(teams.map((team) => team.players.map((player) =>
    coop ? null : player.rating ?? displayedRating(findPlayer(state.state.social, player.name), board)))));
  const ratings = JSON.parse(known) as Array<Array<number | null>>;
  return teams.map((team, teamIndex) => ({
    ...team,
    players: team.players.map((player, index) => ({ ...player, rating: ratings[teamIndex][index] })),
  }));
}

interface Props {
  busy: boolean;
  games: Array<{ game: Game; presentation: MapPresentation; mapSize: string | null }>;
  matchingCount: number;
  totalCount: number;
  batchSize: number;
  previewsLoading: boolean;
  tracking: LiveReplayTracking | null;
  /** Open one game's detail panel. */
  onOpen: (id: number) => void;
  /** Opens the chat player menu on a name in a card's lineup. */
  onPlayerMenu: PlayerMenuOpener;
  onLoadMore: () => void;
}

export function LiveReplayCards(props: Props) {
  const { t } = useTranslation();
  // One pair of clocks for the whole grid, as in the table: a timer per card
  // scales timer work with the result count, and a game that is not waiting on
  // the replay delay gets a stable zero, so `memo` still skips it on the ticks
  // the waiting ones need.
  //
  // The wait is read from the time the grid is drawn; its tick only redraws.
  // The tick stops while nothing is waiting and while a game or replay runs,
  // and a game that started since was counted from that older instant.
  const [ageNow, setAgeNow] = useState(() => Date.now());
  const [, setWaitTick] = useState(() => Date.now());
  const waitNow = Date.now();
  const hasDelayedReplay = props.games.some(({ game }) => replayDelayRemaining(game, waitNow) > 0);

  useForegroundInterval(() => setAgeNow(Date.now()), 60_000, true);

  useForegroundInterval(() => setWaitTick(Date.now()), 1000, hasDelayedReplay);

  return (
    <div className="live-replay-card-wrap">
      <div className="replay-grid">
        {props.games.map(({ game, mapSize }) => (
          <LiveReplayCard
            key={game.id}
            mapSize={mapSize}
            busy={props.busy}
            game={game}
            ageNow={ageNow}
            waitSeconds={replayDelayRemaining(game, waitNow)}
            tracking={props.tracking}
            onOpen={props.onOpen}
            onPlayerMenu={props.onPlayerMenu}
          />
        ))}
      </div>
      <footer className="live-replay-footer">
        <span>
          {t("replays.live.showing", {
            shown: props.games.length,
            matching: props.matchingCount,
            total: props.totalCount,
          })}
        </span>
        <div className="live-replay-footer-actions">
          <span>
            {t(props.previewsLoading ? "replays.live.loadingPreviews" : "replays.live.selectGame")}
          </span>
          {props.games.length < props.matchingCount && (
            <Button className="live-replay-load-more" onClick={props.onLoadMore}>
              {t("replays.live.showMore", {
                count: Math.min(props.batchSize, props.matchingCount - props.games.length),
              })}
            </Button>
          )}
        </div>
      </footer>
    </div>
  );
}

const LiveReplayCard = memo(function LiveReplayCard({
  busy,
  game,
  ageNow,
  waitSeconds,
  tracking,
  onOpen,
  onPlayerMenu,
  mapSize,
}: {
  busy: boolean;
  game: Game;
  /** "10 km", or null when nothing knows it. */
  mapSize: string | null;
  ageNow: number;
  waitSeconds: number;
  tracking: LiveReplayTracking | null;
  onOpen: (id: number) => void;
  onPlayerMenu: PlayerMenuOpener;
}) {
  const { t } = useTranslation();
  const vault = useAppStore((state) => state.state.maps.vault);
  const missions = useAppStore((state) => state.state.coop.missions);
  // The vault's lineup when it has one: the lobby sends names and nothing
  // else, and the API's row for a game carries the faction each player picked.
  // `LiveReplayView` asks for the whole page at once; this only reads the
  // answer, and draws the lobby's names until it arrives.
  const lookup = useAppStore((state) => state.state.replays.onlineLookups?.[game.id]);
  const presentation = mapPresentation(vault, game.map, missions);
  const title = replayCardTitle(game.title, presentation.displayName || game.map);
  const vaultTeams = lookup?.type === "found" ? lookup.payload.teams : [];
  const lineup = vaultTeams.length > 0 ? vaultTeams : liveReplayTeams(game);
  const teams = useLiveRatings(game, lineup);
  const simMods = Object.values(game.simMods);

  // A click that did not land on a control opens the game, which is what the
  // vault's card does with a plain click. That card is one `<button>` and this
  // one cannot be: it holds the watch control and the lineup's player links.
  const opensDetail = (event: { target: EventTarget | null }) =>
    !(event.target as HTMLElement | null)?.closest("button, a");

  return (
    <article
      className="replay-card live-replay-card surface-panel"
      onClick={(event) => {
        if (opensDetail(event)) onOpen(game.id);
      }}
      // Double click watches, as it does on a table row.
      onDoubleClick={(event) => {
        if (!opensDetail(event) || busy || waitSeconds > 0) return;
        ipc.send({
          kind: "Replays",
          command: {
            type: "watchLive",
            payload: { uid: game.id, modName: game.modName, map: game.map },
          },
        });
      }}
    >
      <div className="replay-card-left">
        <span className="replay-card-thumb-wrap">
          <ReplayMapThumb
            url=""
            mapName={game.map}
            className="replay-card-thumb"
            emptyClassName="replay-card-thumb-empty"
            iconSize={32}
          />
          <ReplayThumbGenerate mapName={game.map} />
        </span>
        {/* Everything known about the game, as one grid under the preview
            (#434): how long it has been going used to sit on a line of its
            own between the two, and the id on one under the grid, which read
            as things that had fallen out of it. */}
        <div className="replay-meta-grid muted">
          <ReplayMetaFact
            icon="users"
            label={t("replays.card.players")}
            value={`${liveLineupCount(game)} / ${game.maxPlayers}`}
          />
          {/* Beside the count, in the grid's wider column: "10 min ago" does
              not fit the narrow one. */}
          <ReplayMetaFact
            icon="clock"
            label={t("replays.column.started")}
            value={liveReplayAgeLabel(game, ageNow, t)}
          />
          {/* Only what is known (#434): an unrated lobby's "N/A" and a vanilla
              game's "0 sim mods" were a third of the grid on most cards and
              said nothing. */}
          {game.averageRating > 0 && (
            <ReplayMetaFact
              icon="activity"
              label={t("replays.card.averageRating")}
              value={`~${game.averageRating}`}
            />
          )}
          <ReplayMetaFact
            icon="mods"
            label={t("replays.card.featuredMod")}
            value={game.modName || "faf"}
          />
          <ReplayMetaFact
            icon="play"
            label={t("replays.live.gameType")}
            value={prettyGameType(game.gameType)}
          />
          {/* What the game is running, in the grid rather than in a footer:
              a fact about the game, like the ones above it. */}
          {simMods.length > 0 && (
            <ReplayMetaFact
              icon="mods"
              label={t("replays.detail.simMods")}
              value={t("replays.live.simModCount", { count: simMods.length })}
              detail={simMods.join(", ")}
            />
          )}
          {/* Who hosts it, a fact about the game like the others, so in the
              grid rather than in a footer of its own, where it hung in the
              middle of the card under the lineup (#434). Last, so it can take
              the grid's whole width. */}
          <ReplayMetaFact
            icon="crown"
            label={t("replays.column.host")}
            value={game.host}
          />
        </div>
      </div>
      <div className="replay-card-right">
        {/* The vault card's first row (#434): the title and, at the end of the
            map line, the id, with the way in in the top-right corner beside
            them. The id used to close the fact grid and the button a footer
            of its own, which is where the two cards differed. */}
        <div className="replay-card-top">
          <div className="replay-card-header">
            <span className="replay-card-title" title={title.full} aria-label={title.full}>
              {title.display}
            </span>
            <span className="replay-card-submap muted">
              {t("replays.card.onMap", {
                map: mapSize ? `${presentation.displayName || game.map} (${mapSize})` : presentation.displayName || game.map,
              })}
              <span className="replay-card-id"> · #{game.id}</span>
            </span>
          </div>
          <div className="replay-card-corner live-replay-card-corner">
            <LiveWatchButton
              busy={busy}
              game={game}
              tracking={tracking}
              waitSeconds={waitSeconds}
            />
          </div>
        </div>
        <ReplayCardRoster teams={teams} interactive onPlayerMenu={onPlayerMenu} />
      </div>
    </article>
  );
});
