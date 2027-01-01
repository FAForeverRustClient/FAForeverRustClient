import { useId } from "react";
import { useTranslation } from "../i18n/useTranslation";
import { DateInput } from "./DateInput";
import { dateRangeInvalid } from "../shared/hooks/useDebouncedSearch";
import "./search-panel.css";

interface Props {
  from: string;
  to: string;
  onFromChange: (value: string) => void;
  onToChange: (value: string) => void;
  validateOrder?: boolean;
}

export function SearchDateRange({ from, to, onFromChange, onToChange, validateOrder = false }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const invalid = validateOrder && dateRangeInvalid(from, to);
  return (
    <div className="search-date-range">
      <div className="search-date-range-fields">
        <div className="search-date-bound">
          <label htmlFor={`${id}-from`}>{t("designSystem.dateRange.from")}</label>
          <DateInput id={`${id}-from`} className="search-panel-control" value={from} onChange={onFromChange} aria-invalid={invalid || undefined} />
        </div>
        <div className="search-date-bound">
          <label htmlFor={`${id}-to`}>{t("designSystem.dateRange.to")}</label>
          <DateInput id={`${id}-to`} className="search-panel-control" value={to} onChange={onToChange} aria-invalid={invalid || undefined} />
        </div>
      </div>
      {invalid && <span className="search-number-range-error" role="status">{t("designSystem.dateRange.order")}</span>}
    </div>
  );
}
