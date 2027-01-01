import { useId, type ReactNode } from "react";
import { SearchDateRange } from "../../design-system/SearchDateRange";
import { useTranslation } from "../../i18n/useTranslation";

const GROUP_LABELS = {
  match: "replays.filters.group.match",
  players: "replays.filters.group.players",
  map: "replays.filters.group.map",
  replay: "replays.filters.group.replay",
  playersAndSlots: "replays.filters.group.playersAndSlots",
  mapAndReplay: "replays.filters.group.mapAndReplay",
} as const;

/** Keep all advanced filters in one panel, grouped by the question they answer. */
export function ReplayFilterGroup({ group, children, hideHeading = false, hidden = false, panelId }: { group: keyof typeof GROUP_LABELS; children: ReactNode; hideHeading?: boolean; hidden?: boolean; panelId?: string }) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <section className={`replay-filter-group replay-filter-group-${group}`} aria-label={hideHeading ? t(GROUP_LABELS[group]) : undefined} aria-labelledby={hideHeading ? undefined : id} id={panelId} hidden={hidden} data-replay-category={group}>
      {!hideHeading && <h3 id={id} className="replay-filter-group-label">{t(GROUP_LABELS[group])}</h3>}
      <div className="replay-filter-group-fields">{children}</div>
    </section>
  );
}

export function ReplayDateField({
  from, to, onFromChange, onToChange, children,
}: {
  from: string;
  to: string;
  onFromChange: (value: string) => void;
  onToChange: (value: string) => void;
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <div className="replay-filter-related replay-filter-wide">
      <div className="search-panel-field" role="group" aria-labelledby={id}>
        <span id={id} className="search-panel-label">{t("replays.search.datePlayed")}</span>
        <SearchDateRange from={from} to={to} onFromChange={onFromChange} onToChange={onToChange} validateOrder />
      </div>
      {children}
    </div>
  );
}
