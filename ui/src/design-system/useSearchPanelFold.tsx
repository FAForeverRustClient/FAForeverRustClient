import { useId, useState, type ReactNode } from "react";
import { useTranslation } from "../i18n/useTranslation";
import { Button } from "./Button";
import { Icon } from "./Icon";
import { useNarrowScreen } from "./useNarrowScreen";

interface SearchPanelFold {
  /** For the panel's own class list; empty where the panel is drawn whole. */
  className: string;
  /** The button that unfolds the panel, the panel's first child. Null on a wide screen. */
  toggle: ReactNode;
  /** Folds the panel again, once its search has been asked. */
  fold: () => void;
  unfold: () => void;
  panelId: string;
}

/**
 * A search panel on a phone: one line with the first field, the search and a
 * button for the rest.
 *
 * Laid out whole, the replay search alone was taller than the screen, and the
 * results it is there for started a full page further down.
 *
 * `activeCount` is how many of the folded filters are set, so that a list
 * narrowed by something out of sight says so.
 */
export function useSearchPanelFold(activeCount = 0): SearchPanelFold {
  const { t } = useTranslation();
  const narrow = useNarrowScreen();
  const panelId = useId();
  const [open, setOpen] = useState(false);

  return {
    className: narrow && !open ? " is-folded" : "",
    panelId,
    fold: () => setOpen(false),
    unfold: () => setOpen(true),
    toggle: narrow ? (
      <Button
        className="search-panel-fold"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => setOpen((current) => !current)}
      >
        <Icon name="filter" size={15} />
        {t("lobby.toolbar.filters")}
        {activeCount > 0 ? ` (${activeCount})` : ""}
        <Icon name={open ? "chevronDown" : "chevronRight"} size={13} />
      </Button>
    ) : null,
  };
}
