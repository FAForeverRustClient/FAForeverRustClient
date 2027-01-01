import type { FormEventHandler, ReactNode, Ref } from "react";
import { Button } from "../../design-system/Button";
import { SearchInput, SearchPanel, SearchPanelSubmit, SearchPanelToggle } from "../../design-system/SearchPanel";
import { useTranslation } from "../../i18n/useTranslation";
import type { ReplayQuery } from "../../ipc/bindings";

type ReplayFields = Pick<ReplayQuery, "player" | "map" | "replayId">;

export function ReplaySearchBar({
  form, set, scopes, gameMode, onExactPlayerChange, quickFilters, expanded, onToggle, count, mobileCount, invalid = false, onClear, onSubmit, children, formRef, keepAdvancedMounted = false,
}: {
  formRef?: Ref<HTMLFormElement>;
  form: ReplayFields & { exactPlayer: boolean };
  scopes: ReactNode;
  gameMode: ReactNode;
  onExactPlayerChange: (value: boolean) => void;
  quickFilters?: ReactNode;
  expanded: boolean;
  onToggle: () => void;
  count: number;
  mobileCount: number;
  invalid?: boolean;
  keepAdvancedMounted?: boolean;
  onClear?: () => void;
  onSubmit: FormEventHandler<HTMLFormElement>;
  set: (key: keyof ReplayFields, value: string) => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <SearchPanel
      formRef={formRef}
      className="vault-search"
      activeCount={mobileCount}
      foldOnSubmit={!invalid}
      noValidate={keepAdvancedMounted}
      onSubmit={onSubmit}
      secondary={scopes}
      actions={(
        <>
          <SearchPanelToggle expanded={expanded} count={count} onClick={onToggle} />
          {onClear && <Button onClick={onClear}>{t("replays.search.clear")}</Button>}
        </>
      )}
      advanced={(expanded || keepAdvancedMounted) && <div hidden={!expanded} className="vault-search-advanced search-panel-advanced">{children}</div>}
    >
      <div className="vault-search-query">
        <div className="replay-query-player">
          <SearchInput
            label={t("replays.search.player")}
            icon="user"
            title={t("replays.search.playerTooltip")}
            value={form.player}
            onChange={(event) => set("player", event.target.value)}
          />
          <label className="search-panel-check replay-query-exact" title={t("replays.search.exactPlayerHint")}>
            {t("replays.search.exactNameShort")}
            <input
              type="checkbox"
              aria-label={t("replays.search.exactPlayer")}
              checked={form.exactPlayer}
              onChange={(event) => onExactPlayerChange(event.target.checked)}
            />
          </label>
        </div>
        <SearchInput
          label={t("replays.search.map")}
          className="replay-query-name"
          icon="maps"
          value={form.map}
          onChange={(event) => set("map", event.target.value)}
        />
        <SearchInput
          label={t("replays.search.replayId")}
          className="replay-query-id"
          icon="replays"
          inputMode="numeric"
          value={form.replayId}
          onChange={(event) => set("replayId", event.target.value)}
        />
        <div className="replay-query-mode">{gameMode}</div>
        {quickFilters && <div className="replay-query-quick">{quickFilters}</div>}
        <SearchPanelSubmit label={t("replays.search.submit")} />
      </div>
    </SearchPanel>
  );
}
