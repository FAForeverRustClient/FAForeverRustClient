import { Button } from "../../design-system/Button";
import type { MessageKey } from "../../i18n";
import { useTranslation } from "../../i18n/useTranslation";
import type { ReplaySortField } from "../../ipc/bindings";
import type { LocalReplaySortField } from "./local/localReplayQuery";

export const ONLINE_SORT_LABELS: Record<ReplaySortField, MessageKey> = {
  startTime: "replays.search.sort.datePlayed",
  endTime: "replays.search.sort.dateFinished",
  duration: "replays.search.sort.duration",
  reviewScore: "replays.search.sort.reviewScore",
  title: "replays.search.sort.gameTitle",
  id: "replays.search.sort.replayId",
  victoryCondition: "replays.search.sort.victoryCondition",
  averageRating: "replays.search.sort.averageRating",
};

export const LOCAL_SORT_LABELS: Record<LocalReplaySortField, MessageKey> = {
  date: "replays.search.sort.datePlayed",
  title: "replays.search.sort.gameTitle",
  map: "replays.search.sort.mapName",
  players: "replays.search.sort.playerCount",
  size: "replays.search.sort.fileSize",
};

type Order<F> = { sortBy: F; sortDescending: boolean };

export function ReplaySort<F extends string>({ query, labels, onChange }: {
  query: Order<F>;
  labels: Record<F, MessageKey>;
  onChange: (order: Order<F>) => void;
}) {
  const { t } = useTranslation();
  const { sortBy, sortDescending } = query;
  return (
    <div className="vault-search-order">
      <label className="online-replay-page-size">
        <select
          className="vault-input"
          aria-label={t("replays.search.sortBy")}
          title={t("replays.search.sortBy")}
          value={sortBy}
          onChange={(event) => onChange({ sortBy: event.target.value as F, sortDescending })}
        >
          {(Object.keys(labels) as F[]).map((field) => (
            <option key={field} value={field}>{t(labels[field])}</option>
          ))}
        </select>
      </label>
      <Button
        aria-label={t(sortDescending ? "replays.search.descendingAria" : "replays.search.ascendingAria")}
        title={t(sortDescending ? "replays.search.descending" : "replays.search.ascending")}
        onClick={() => onChange({ sortBy, sortDescending: !sortDescending })}
      >
        {sortDescending ? "↓" : "↑"}
      </Button>
    </div>
  );
}
