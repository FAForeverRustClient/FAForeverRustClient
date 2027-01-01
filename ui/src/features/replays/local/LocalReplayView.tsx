import { useEffect, useMemo, useRef, useState } from "react";
import { Button } from "../../../design-system/Button";
import { Icon } from "../../../design-system/Icon";
import { Modal } from "../../../design-system/Modal";
import { Pagination } from "../../../design-system/Pagination";
import type { CoopMission, LocalReplay, ReplayTeam, MapSummary } from "../../../ipc/bindings";
import { ipc } from "../../../ipc/client";
import { native } from "../../../ipc/native";
import { useAppStore } from "../../../store/store";
import { formatBytes } from "../../../shared/format/formatBytes";
import { loadStatusNote } from "../../../shared/loadStatusNote";
import { loadStoredSet, saveStoredSet } from "../../../shared/storage";
import { mapPresentation } from "../../../shared/mapPresentation";
import { formatShortDate } from "../../../shared/format/dates";
import { formatDuration } from "../../../shared/format/durations";
import { usePlayerMenu } from "../../../shared/hooks/usePlayerMenu";
import { LocalReplaySearch } from "./LocalReplaySearch";
import { ReplayLibraryCard, type ReplayCardData } from "../ReplayCard";
import { ReplayDetailPanel, localReplayToVaultReplay } from "../ReplayDetailPanel";
import { ReplaySort, LOCAL_SORT_LABELS } from "../ReplaySort";
import { ReplayViewSwitch, type ReplayViewMode } from "../ReplayViewSwitch";
import {
  formatReplayListAge,
  formatReplayListTime,
  ReplayList,
  type ReplayListGroup,
} from "../ReplayList";
import {
  EMPTY_LOCAL_REPLAY_QUERY,
  filterLocalReplays,
  localReplayTimestamp,
  nextLocalDetailLimit,
  type LocalReplayQuery,
} from "./localReplayQuery";
import "./local-replays.css";
import "../online-replays.css";
import { t, type MessageKey } from "../../../i18n";
import { useTranslation } from "../../../i18n/useTranslation";
import { isFilterRecord, useRememberedFilter } from "../../../shared/filterMemory";

/// A hundred rows a page, which is what the archive's owner asked for and what
/// the Java client's local section offers. Nothing is fetched per row: the
/// whole folder is already in memory by the time it is paged, so the cost of a
/// larger page is the rows the browser lays out, not the disk.
const PAGE_SIZE = 100;
const LOCAL_WATCHED_STORAGE_KEY = "faf-watched-local-replays";

function localReplayKey(replay: LocalReplay): string {
  return replay.uid === null ? replay.path : `uid:${replay.uid}`;
}

const openFile = (path: string) =>
  ipc.send({ kind: "Replays", command: { type: "openFile", payload: { path } } });
/// How many of the newest replays have their headers read up front, and the
/// size of every later run. Deliberately not tied to the page size: this is a
/// wait the user pays on opening the tab, and reading a thousand headers to
/// fill the first page of a hundred would be paying it ten times over. Paging
/// past what is loaded asks for more.
const INITIAL_DETAIL_LIMIT = 360;
/// The limit is required, and that is the fix rather than a style choice.
///
/// It used to default, and `onRefresh={loadLocal}` therefore handed the click's
/// own `MouseEvent` to a parameter typed `number`: the payload went to
/// `JSON.stringify`, hit React's synthetic event pointing back at the button it
/// came from, and every press of Refresh raised "Converting circular structure
/// to JSON" over the replay list. `onRefresh` is typed `() => void`, which a
/// function with a defaulted parameter satisfies, so nothing caught it.
/** How long after a game ends the folder is read again: see the effect using it. */
const GAME_END_RESCAN_DELAY_MS = 2000;

const loadLocal = (limit: number) =>
  ipc.send({ kind: "Replays", command: { type: "loadLocal", payload: { limit } } });
const deleteLocal = (path: string) =>
  ipc.send({ kind: "Replays", command: { type: "deleteLocal", payload: { path } } });

/** Starts in the client's replay folder; a folder that cannot be made is no reason not to open. */
function pickReplayFile(): void {
  ipc.run(native.clientFolderPath("replays")
    .catch(() => undefined)
    .then((replays) => native.selectFile({
      filters: [{ name: "FAF Replay", extensions: ["fafreplay", "scfareplay"] }],
      defaultPath: replays,
    }))
    .then((path) => {
      if (path) openFile(path);
    }));
}

const LOCAL_STATUS_LABELS: Record<LocalReplay["status"], MessageKey> = {
  complete: "replays.local.status.complete",
  unread: "replays.local.status.unread",
  incomplete: "replays.local.status.incomplete",
  legacy: "replays.local.status.legacy",
  broken: "replays.local.status.broken",
};

function localStatusLabel(status: LocalReplay["status"]): string {
  return t(LOCAL_STATUS_LABELS[status]);
}

function localStatusTone(status: LocalReplay["status"]): "ok" | "warn" | "error" | "muted" {
  switch (status) {
    case "complete": return "ok";
    case "broken": return "error";
    case "incomplete":
    case "legacy":
      return "warn";
    // Not a problem with the file: its header simply has not been read yet.
    case "unread":
      return "muted";
  }
}

function localReplayTeams(replay: LocalReplay): ReplayTeam[] {
  return replay.teams.map((team) => ({
    team: team.team === "null" ? -1 : Number.parseInt(team.team, 10) || 0,
    players: team.players.map((player) => ({
      name: player.name,
      faction: player.faction,
      rating: player.rating,
      outcome: "",
      score: null,
    })),
  }));
}

function localReplayCard(
  replay: LocalReplay,
  vault: MapSummary[],
  missions: CoopMission[],
): ReplayCardData {
  const presentation = replay.map ? mapPresentation(vault, replay.map, missions) : null;
  const timestamp = localReplayTimestamp(replay);
  return {
    uid: replay.uid ?? 0,
    idLabel: replay.uid === null ? t("replays.local.noReplayId") : `#${replay.uid}`,
    title: replay.title || replay.fileName,
    map: presentation?.displayName || replay.map || t("replays.local.mapUnavailable"),
    mapThumbnailUrl: presentation?.thumbnailUrl || "",
    modName: replay.modName || "faf",
    startTime: timestamp > 0 ? new Date(timestamp).toISOString() : "",
    teams: localReplayTeams(replay),
    averageRating: replay.averageRating,
    // The envelope gives the wall clock; the sim's own length would mean
    // walking the command stream of every file in the folder.
    gameDurationSeconds: null,
    durationSeconds: replay.durationSeconds,
    reviewsAverage: null,
    reviewsCount: null,
    footerNote: localStatusLabel(replay.status),
  };
}

export function LocalReplayView({ busy }: { busy: boolean }) {
  const { t } = useTranslation();
  // See `OnlineReplayView`: one menu for the whole tab, not one per card.
  const { openPlayerMenu, playerMenu } = usePlayerMenu();
  const local = useAppStore((s) => s.state.replays.local);
  const localStatus = useAppStore((s) => s.state.replays.localStatus);
  const mapVault = useAppStore((s) => s.state.maps.vault);
  // A campaign mission is not a vault map: its name and artwork only exist in
  // the co-op catalogue, which the Replays tab loads for exactly this reason.
  const missions = useAppStore((s) => s.state.coop.missions);
  const self = useAppStore((s) => s.state.auth.player?.name ?? "");
  const offline = useAppStore((s) => s.state.auth.mode === "offline");
  const browsing = useAppStore((s) => s.state.settings.browsing);
  const viewMode: ReplayViewMode = browsing.replaysView;
  const setViewMode = (mode: ReplayViewMode) => {
    void ipc.send({
      kind: "Settings",
      command: {
        type: "patchBrowsing",
        payload: { patch: { replaysView: mode } },
      },
    });
  };
  // The archive opens unfiltered, and the search bar shows the filter it is
  // under.
  //
  // It used to open on a query built from the account's own name and then hand
  // the search bar a copy with the player blanked out, so the list was narrowed to
  // the account's own games while the Player box looked empty. On a real
  // archive that reads as the tab being broken: "76 of 2780 replays" with
  // nothing filled in, games missing that are plainly in the folder, and a
  // Clear button that appears to *add* two and a half thousand replays rather
  // than remove a filter. The filter also drops every row whose roster this
  // client has not read -- the `unread` tail beyond the detail limit, a file
  // too damaged to name its players -- because a replay with no roster matches
  // nobody. "My replays" is still one click away, and now says so when it is on.
  //
  // Remembered as the filter setting says (#447), like every list's filters.
  const [query, setQuery] = useRememberedFilter<LocalReplayQuery>(
    "replays.local",
    EMPTY_LOCAL_REPLAY_QUERY,
    isFilterRecord,
  );
  const [page, setPage] = useState(1);
  const [watched, setWatched] = useState<Set<string>>(() =>
    loadStoredSet(LOCAL_WATCHED_STORAGE_KEY, (value): value is string => typeof value === "string"),
  );
  // "Where do I find the ones I marked?" The mark is per install and lives in
  // this browser's storage, so no query can carry it; it narrows the result of
  // one instead.
  const [watchedOnly, setWatchedOnly] = useRememberedFilter("replays.local.watched", false, (value) => typeof value === "boolean");
  const [openReplay, setOpenReplay] = useState<LocalReplay | null>(null);
  const [pendingDelete, setPendingDelete] = useState<LocalReplay | null>(null);
  const note = loadStatusNote(localStatus, t("replays.local.scanning"), t("replays.local.scanFailed"));

  useEffect(() => {
    // Every time the tab is opened, not only the first time.
    //
    // The guard used to be `localStatus === "idle"`, which is true exactly
    // once per run of the client: the folder was scanned when the tab was
    // first opened and never again. So a game played after that left a file
    // the list could not know about, and "new replays don't show up in local"
    // was the whole of it -- the file is written, the list is simply the one
    // from before it existed. Pressing Refresh or restarting the client showed
    // it, which is what made the report sound like a parser bug.
    //
    // This view is unmounted when the sub-tab changes and mounted again when
    // it comes back, so this effect is the right place for it; the status it
    // used to consult lives in the store, which is what outlived the mount and
    // made the scan happen once per run of the client rather than once per
    // visit.
    //
    // A scan is a directory read plus a bounded header read for the newest
    // `INITIAL_DETAIL_LIMIT` files, sixteen at a time: the same work Refresh
    // does, and the rows already in the store stay on screen while it runs.
    loadLocal(INITIAL_DETAIL_LIMIT);
    // The archive itself is a folder on this disk, but the vault is what turns
    // a folder name into a map's title, and asking for it needs an account.
    if (offline) return;
    ipc.send({ kind: "Maps", command: { type: "loadVault" } });
  }, [offline]);

  useEffect(() => {
    setPage(1);
  }, [query, watchedOnly]);

  // Paging into the part of the archive whose headers were never read: ask for
  // enough to cover it, plus the same run again so the next few pages are
  // already there.
  const [detailLimit, setDetailLimit] = useState(INITIAL_DETAIL_LIMIT);

  // A game that ends while this tab is open (#292). Opening the tab reads
  // the folder, but a replay written after that was only found by a
  // Refresh or another visit, which is what "local replays take ages to
  // appear" was. The recorder writes the file once the game has closed its
  // stream, a moment after the game itself ends, so the read waits that
  // moment out.
  const joinType = useAppStore((state) => state.state.lobby.join.type);
  const wasPlaying = useRef(false);
  useEffect(() => {
    const playing = joinType === "inGame" || joinType === "launched";
    const ended = wasPlaying.current && !playing;
    wasPlaying.current = playing;
    if (!ended) return;
    const timer = window.setTimeout(() => loadLocal(detailLimit), GAME_END_RESCAN_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [joinType, detailLimit]);
  const replayNotes = useAppStore((state) => state.state.settings.social.replayNotes);

  const matching = useMemo(
    () => filterLocalReplays(
      local,
      query,
      (replay) => replay.map ? mapPresentation(mapVault, replay.map, missions).displayName : "",
      replayNotes,
    ),
    [local, mapVault, missions, query, replayNotes],
  );
  const filtered = useMemo(
    () => watchedOnly ? matching.filter((replay) => watched.has(localReplayKey(replay))) : matching,
    [matching, watched, watchedOnly],
  );
  const watchedCount = useMemo(
    () => matching.filter((replay) => watched.has(localReplayKey(replay))).length,
    [matching, watched],
  );
  const totalPages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE));
  const currentPage = Math.min(page, totalPages);
  const pageReplays = useMemo(
    () => filtered.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE),
    [filtered, currentPage],
  );

  // Reaching the end of what has been read asks for the next run, and so does
  // landing on a page that is showing rows whose headers were never read.
  //
  // Waiting until the user goes *past* the loaded set cannot work while a
  // player filter is on: an unread replay has no roster, so it matches nobody
  // and the pager ends where the read files end, with no page left to walk
  // onto. Without that filter the unread rows are listed like any other, which
  // puts page 11 of a large archive comfortably inside the pager and fills it
  // with file names and nothing else. Asking for whatever the page on screen
  // actually needs covers both.
  const nextLimit = useMemo(
    () => nextLocalDetailLimit({
      all: local,
      page: pageReplays,
      detailLimit,
      atLastPage: currentPage >= totalPages,
      batch: INITIAL_DETAIL_LIMIT,
    }),
    [local, pageReplays, detailLimit, currentPage, totalPages],
  );
  useEffect(() => {
    if (nextLimit === null) return;
    setDetailLimit(nextLimit);
    loadLocal(nextLimit);
  }, [nextLimit]);

  const featuredMods = useMemo(
    () => [...new Set(local.map((replay) => replay.modName).filter(Boolean))].sort(),
    [local],
  );

  const grouped = useMemo(() => {
    if (query.sortBy !== "date") return [{ label: t("replays.list.results"), replays: pageReplays }];
    const groups: Array<{ label: string; replays: LocalReplay[] }> = [];
    for (const replay of pageReplays) {
      const label = formatShortDate(localReplayTimestamp(replay), t("replays.list.unknownDate"));
      const current = groups[groups.length - 1];
      if (current?.label === label) current.replays.push(replay);
      else groups.push({ label, replays: [replay] });
    }
    return groups;
  }, [pageReplays, query.sortBy, t]);

  // The way back out of an offline session, offered where the session actually
  // is. Settings has the same control, which is two clicks away and named after
  // leaving rather than after arriving: somebody watching their own replays and
  // deciding to sign in should not have to go looking for that.
  const signIn = () => ipc.send({ kind: "Auth", command: { type: "logoutTest" } });

  const setWatchedMark = (replay: LocalReplay, marked: boolean) => {
    const key = localReplayKey(replay);
    if (watched.has(key) === marked) return;
    const next = new Set(watched);
    if (marked) next.add(key);
    else next.delete(key);
    setWatched(next);
    saveStoredSet(LOCAL_WATCHED_STORAGE_KEY, next);
  };

  const markWatchedAndOpen = (replay: LocalReplay) => {
    setWatchedMark(replay, true);
    openFile(replay.path);
  };

  return (
    <>
      <LocalReplaySearch
        initialQuery={query}
        self={self}
        featuredMods={featuredMods}
        onSearch={setQuery}
      />
      <div className="online-replay-view-bar">
        <div className="online-replay-view-bar-left">
          <span className="muted">{t("replays.local.countOfTotal", {
            shown: filtered.length,
            total: local.length,
            count: local.length,
          })}</span>
          {note && <span className="online-replay-status-note muted">· {note}</span>}
        </div>
        <div className="online-replay-view-bar-right">
          <ReplaySort
            query={query}
            labels={LOCAL_SORT_LABELS}
            onChange={(order) => setQuery({ ...query, ...order })}
          />
          <Button
            disabled={localStatus.type === "loading"}
            aria-label={t("replays.search.refresh")}
            title={t("replays.search.refresh")}
            onClick={() => loadLocal(detailLimit)}
          >
            <Icon name="refresh" size={15} />
          </Button>
          <Button disabled={busy} onClick={pickReplayFile}>{t("replays.search.openFile")}</Button>
          {offline && (
            <Button className="local-replay-sign-in" onClick={signIn}>
              <Icon name="users" size={14} /> {t("auth.signIn")}
            </Button>
          )}
          <Button
            className={watchedOnly ? "local-replay-watched-filter is-on" : "local-replay-watched-filter"}
            aria-pressed={watchedOnly}
            disabled={!watchedOnly && watchedCount === 0}
            title={t("replays.local.watchedOnlyHint")}
            onClick={() => setWatchedOnly((on) => !on)}
          >
            <Icon name="eye" size={14} /> {t("replays.local.watchedOnly", { count: watchedCount })}
          </Button>
          <ReplayViewSwitch value={viewMode} onChange={setViewMode} />
        </div>
      </div>
      {localStatus.type === "ready" && filtered.length === 0 ? (
        <div className="live-replay-empty surface-panel">
          <Icon name={watchedOnly ? "eye" : local.length === 0 ? "replays" : "search"} size={22} />
          <h3>{t(watchedOnly
            ? "replays.local.noneWatched"
            : local.length === 0 ? "replays.local.noneFound" : "replays.local.noneMatch")}</h3>
          <p>{t(watchedOnly
            ? "replays.local.noneWatchedHint"
            : local.length === 0 ? "replays.local.noneFoundHint" : "replays.local.noneMatchHint")}</p>
        </div>
      ) : pageReplays.length > 0 && viewMode === "tiles" ? (
        <>
          <div className="replay-grid">
            {pageReplays.map((replay) => (
              <ReplayLibraryCard
                key={replay.path}
                replay={localReplayCard(replay, mapVault, missions)}
                watched={watched.has(localReplayKey(replay))}
                selected={openReplay?.path === replay.path}
                watch={replay.watchable ? {
                  label: t("replays.detail.watch"),
                  ariaLabel: t("replays.list.watchAria", {
                    name: replay.title || replay.fileName,
                  }),
                  disabled: busy,
                  onClick: () => markWatchedAndOpen(replay),
                } : undefined}
                onOpen={() => setOpenReplay(replay)}
                onDoubleClick={() => replay.watchable && !busy && markWatchedAndOpen(replay)}
                onPlayerMenu={openPlayerMenu}
              />
            ))}
          </div>
          {totalPages > 1 && (
            <div className="vault-pagination">
              <Pagination
                currentPage={currentPage}
                totalPages={totalPages}
                showNumberedLast
                onPageChange={setPage}
                ariaLabel={t("replays.local.pagesAria")}
              />
            </div>
          )}
        </>
      ) : pageReplays.length > 0 && (
        <>
          <ReplayList
            groups={grouped.map<ReplayListGroup>((group) => ({
              label: group.label,
              rows: group.replays.map((replay) => {
                const presentation = replay.map ? mapPresentation(mapVault, replay.map, missions) : null;
                const replayTimestamp = localReplayTimestamp(replay);
                const mapName = presentation?.displayName || replay.map || replay.fileName;
                const replayDetails = [
                  replay.recorder || t("replays.local.noRecorder"),
                  formatBytes(replay.fileSizeBytes),
                  replay.uid === null ? t("replays.local.noReplayId") : `#${replay.uid}`,
                ].join(" · ");
                const simModLabel = replay.simMods.length === 0
                  ? t("replays.local.noSimMods")
                  : t("replays.local.simModCount", { count: replay.simMods.length });
                return {
                  key: replay.path,
                  mapName,
                  mapThumbnailUrl: presentation?.thumbnailUrl || "",
                  game: {
                    primary: replay.title || replay.fileName,
                    secondary: mapName,
                  },
                  played: {
                    primary: formatReplayListTime(replayTimestamp),
                    secondary: formatReplayListAge(replayTimestamp),
                  },
                  players: { primary: replay.numPlayers > 0 ? String(replay.numPlayers) : t("common.notAvailable") },
                  rating: { primary: replay.averageRating === null ? t("common.notAvailable") : String(replay.averageRating) },
                  mod: {
                    primary: replay.modName || "faf",
                    secondary: simModLabel,
                  },
                  duration: {
                    primary: formatDuration(replay.durationSeconds, t("common.notAvailable")),
                    secondary: replay.durationSeconds === null
                      ? t("replays.local.notRecorded")
                      : t("replays.local.realTime"),
                  },
                  replay: {
                    primary: localStatusLabel(replay.status),
                    secondary: replayDetails,
                    tone: localStatusTone(replay.status),
                  },
                  selected: openReplay?.path === replay.path,
                  watched: watched.has(localReplayKey(replay)),
                  onSelect: () => setOpenReplay(replay),
                  onActivate: replay.watchable && !busy ? () => markWatchedAndOpen(replay) : undefined,
                  iconActions: [
                    {
                      icon: "eye",
                      pressed: watched.has(localReplayKey(replay)),
                      ariaLabel: t(watched.has(localReplayKey(replay))
                        ? "replays.watched.unmarkAria"
                        : "replays.watched.markAria", { name: replay.title || replay.fileName }),
                      title: t(watched.has(localReplayKey(replay))
                        ? "replays.watched.unmark"
                        : "replays.watched.mark"),
                      onClick: () => setWatchedMark(replay, !watched.has(localReplayKey(replay))),
                    },
                    {
                      icon: "close",
                      ariaLabel: t("replays.local.deleteAria", { name: replay.title || replay.fileName }),
                      title: t("replays.local.delete"),
                      onClick: () => setPendingDelete(replay),
                    },
                  ],
                };
              }),
            }))}
            footer={<><span>{t("replays.local.footerCount", { shown: pageReplays.length, total: filtered.length })}</span><span>{t("replays.list.openHint")}</span></>}
          />
          {totalPages > 1 && (
            <div className="vault-pagination">
              <Pagination
                currentPage={currentPage}
                totalPages={totalPages}
                showNumberedLast
                onPageChange={setPage}
                ariaLabel={t("replays.local.pagesAria")}
              />
            </div>
          )}
        </>
      )}
      {openReplay && (
        <ReplayDetailPanel
          replay={localReplayToVaultReplay(openReplay, mapVault, missions)}
          busy={busy}
          source="local"
          localPath={openReplay.path}
          downloadState="downloaded"
          watched={watched.has(localReplayKey(openReplay))}
          onToggleWatched={() => setWatchedMark(openReplay, !watched.has(localReplayKey(openReplay)))}
          onClose={() => setOpenReplay(null)}
          onWatch={() => {
            markWatchedAndOpen(openReplay);
            setOpenReplay(null);
          }}
          onPlayerMenu={openPlayerMenu}
        />
      )}
      {pendingDelete && (
        <Modal onClose={() => setPendingDelete(null)}>
          <div className="local-delete-dialog">
            <h2>{t("replays.local.confirmDelete")}</h2>
            <p>{t("replays.local.confirmDeleteBody", { name: pendingDelete.title || pendingDelete.fileName })}</p>
            <div>
              <Button onClick={() => setPendingDelete(null)}>{t("replays.local.cancel")}</Button>
              <Button className="local-delete-confirm" onClick={() => { deleteLocal(pendingDelete.path); setPendingDelete(null); }}>{t("replays.local.delete")}</Button>
            </div>
          </div>
        </Modal>
      )}
      {playerMenu}
    </>
  );
}
