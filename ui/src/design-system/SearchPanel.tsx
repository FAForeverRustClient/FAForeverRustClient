import type { FormEventHandler, InputHTMLAttributes, ReactNode, Ref } from "react";
import { Button } from "./Button";
import { Icon, type IconName } from "./Icon";
import "./search-panel.css";
import { useTranslation } from "../i18n/useTranslation";
import { useSearchPanelFold } from "./useSearchPanelFold";

interface SearchPanelProps {
  children: ReactNode;
  actions?: ReactNode;
  secondary?: ReactNode;
  advanced?: ReactNode;
  onSubmit?: FormEventHandler<HTMLFormElement>;
  formRef?: Ref<HTMLFormElement>;
  className?: string;
  /** How many filters outside the first field are set; shown while a phone folds them away. */
  activeCount?: number;
  /** Keep the narrow search visible when submission needs a correction. */
  foldOnSubmit?: boolean;
  noValidate?: boolean;
}

/** Shared two-tier search surface used by data-heavy catalogue screens. */
export function SearchPanel({
  children,
  actions,
  secondary,
  advanced,
  onSubmit,
  formRef,
  className = "",
  activeCount = 0,
  foldOnSubmit = true,
  noValidate = false,
}: SearchPanelProps) {
  const fold = useSearchPanelFold(activeCount);
  return (
    <form
      ref={formRef}
      noValidate={noValidate}
      id={fold.toggle ? fold.panelId : undefined}
      className={`search-panel surface-panel${actions ? " search-panel-catalogue" : ""} ${className}`.trim() + fold.className}
      onSubmit={(event) => {
        if (foldOnSubmit) fold.fold();
        else fold.unfold();
        onSubmit?.(event);
      }}
    >
      {fold.toggle}
      {actions && secondary && <div className="search-panel-secondary">{secondary}</div>}
      <div className="search-panel-primary">
        {actions ? (
          <>
            <div className="search-panel-query">{children}</div>
            <div className="search-panel-actions">{actions}</div>
          </>
        ) : children}
      </div>
      {!actions && secondary && <div className="search-panel-secondary">{secondary}</div>}
      {advanced}
    </form>
  );
}

/** A free-text filter keeps its accessible name when a saved query fills it. */
export function SearchInput({
  label,
  icon,
  className = "",
  title = label,
  ...input
}: Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "placeholder"> & {
  label: string;
  icon?: IconName;
}) {
  return (
    <div className={`search-panel-input ${className}`.trim()}>
      {icon && <Icon name={icon} size={15} />}
      <input
        className="search-panel-control"
        type="search"
        aria-label={label}
        placeholder={label}
        title={title}
        {...input}
      />
    </div>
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
