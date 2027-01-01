import { useId, useState } from "react";
import "./search-panel.css";

export function integerRangeError(low: number | null, high: number | null, min: number, max: number): "bounds" | "order" | null {
  if ([low, high].some((value) => value !== null && (!Number.isInteger(value) || value < min || value > max))) return "bounds";
  if (low !== null && high !== null && low > high) return "order";
  return null;
}

/** Compact independent integer bounds; a blank side leaves it unbounded. */
export function NumberRangeFields({
  label, lowLabel, highLabel, low, high, min, max, onLow, onHigh, constrainOrder = false, errorMessage,
}: {
  label: string;
  lowLabel: string;
  highLabel: string;
  low: number | null;
  high: number | null;
  min: number;
  max: number;
  onLow: (value: number | null) => void;
  onHigh: (value: number | null) => void;
  /** Form-backed filters retain invalid draft values for validation at submit. */
  constrainOrder?: boolean;
  errorMessage?: string;
}) {
  const errorId = useId();
  return (
    <div className="search-panel-field search-number-range" role="group" aria-label={label}>
      <span className="search-panel-label">{label}</span>
      <div className="search-number-range-fields">
        <NumberBound label={lowLabel} value={low} onChange={onLow} min={min} max={max} retainInvalid={constrainOrder} errorId={errorMessage ? errorId : undefined} />
        <NumberBound label={highLabel} value={high} onChange={onHigh} min={min} max={max} retainInvalid={constrainOrder} errorId={errorMessage ? errorId : undefined} />
      </div>
      {errorMessage && <span className="search-number-range-error" role="status" id={errorId}>{errorMessage}</span>}
    </div>
  );
}

/** Keep an intermediate digit visible while typing a multi-digit bound.
 * Rejecting the first "1" would make 10-16 impossible in a 2-16 range. */
function NumberBound({
  label, value, onChange, min, max, retainInvalid, errorId,
}: {
  label: string;
  value: number | null;
  onChange: (value: number | null) => void;
  min: number;
  max: number;
  retainInvalid: boolean;
  errorId?: string;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <label className="search-number-bound">
      <span>{label}</span>
      <input
        type="number"
        min={min}
        max={max}
        aria-invalid={Boolean(errorId)}
        data-search-draft-invalid={draft !== null || undefined}
        aria-describedby={errorId}
        step={1}
        placeholder="-"
        className="search-panel-control"
        value={draft ?? value ?? ""}
        onChange={(event) => {
          const raw = event.target.value;
          const next = event.target.valueAsNumber;
          if (raw === "") {
            setDraft(null);
            onChange(null);
          } else if ((retainInvalid && Number.isFinite(next)) || (Number.isInteger(next) && next >= min && next <= max)) {
            setDraft(null);
            onChange(next);
          } else {
            setDraft(raw);
          }
        }}
        onBlur={() => setDraft(null)}
      />
    </label>
  );
}
