import type { FormEventHandler, ReactNode } from "react";
import { Button } from "./Button";
import { Icon } from "./Icon";
import "./search-panel.css";
import { useTranslation } from "../i18n/useTranslation";
import { useSearchPanelFold } from "./useSearchPanelFold";

interface SearchPanelProps {
  children: ReactNode;
  secondary?: ReactNode;
  advanced?: ReactNode;
  onSubmit?: FormEventHandler<HTMLFormElement>;
  className?: string;
  /** How many filters outside the first field are set; shown while a phone folds them away. */
  activeCount?: number;
}

/** Shared two-tier search surface used by data-heavy catalogue screens. */
export function SearchPanel({
  children,
  secondary,
  advanced,
  onSubmit,
  className = "",
  activeCount = 0,
}: SearchPanelProps) {
  const fold = useSearchPanelFold(activeCount);
  return (
    <form
      id={fold.toggle ? fold.panelId : undefined}
      className={`search-panel surface-panel ${className}`.trim() + fold.className}
      onSubmit={(event) => {
        fold.fold();
        onSubmit?.(event);
      }}
    >
      {fold.toggle}
      <div className="search-panel-primary">{children}</div>
      {secondary && <div className="search-panel-secondary">{secondary}</div>}
      {advanced}
    </form>
  );
}

export function SearchField({
  label,
  children,
  className = "",
}: {
  label: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <label className={`search-panel-field ${className}`.trim()}>
      <span className="search-panel-label">{label}</span>
      {children}
    </label>
  );
}

export function SearchPanelSubmit({
  disabled = false,
  label,
}: {
  disabled?: boolean;
  label?: string;
}) {
  const { t } = useTranslation();
  return (
    <Button type="submit" variant="primary" className="search-panel-submit" disabled={disabled}>
      <Icon name="search" size={15} /> {label ?? t("designSystem.searchPanel.search")}
    </Button>
  );
}

export function SearchPanelToggle({
  expanded,
  count = 0,
  onClick,
}: {
  expanded: boolean;
  count?: number;
  onClick: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Button className="search-panel-toggle" aria-expanded={expanded} onClick={onClick}>
      <Icon name="filter" size={15} />
      {expanded ? t("designSystem.searchPanel.fewer") : count > 0 ? t("designSystem.searchPanel.moreCount", { count }) : t("designSystem.searchPanel.more")}
    </Button>
  );
}
