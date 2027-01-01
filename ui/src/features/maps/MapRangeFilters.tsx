import { useTranslation } from "../../i18n/useTranslation";
import { kilometresLabel } from "../../shared/mapPresentation";
import { NumberRangeFields } from "../../design-system/NumberRangeFields";
import "../../design-system/range-slider.css";

const MAP_SIZES = [0, 64, 128, 256, 512, 1024, 2048, 4096];

export function MapDimensions({
  width, height, onWidth, onHeight,
}: {
  width: number;
  height: number;
  onWidth: (value: number) => void;
  onHeight: (value: number) => void;
}) {
  const { t } = useTranslation();
  const dimension = (label: string, value: number, onChange: (value: number) => void) => {
    const sizes = MAP_SIZES.includes(value) ? MAP_SIZES : [...MAP_SIZES, value].sort((a, b) => a - b);
    const shown = value === 0 ? t("maps.view.any") : t("common.kilometres", { size: kilometresLabel(value) });
    return (
      <label className="range-slider maps-dimension">
        <span className="range-slider-head maps-dimension-caption">
          <span>{label}</span>
          <span className={`range-slider-value${value === 0 ? " is-any" : ""}`}>{shown}</span>
        </span>
        <span className="range-slider-track">
          <span className="range-slider-rail" aria-hidden="true" />
          <input
            className={`range-slider-input${value === 0 ? " is-unbounded" : ""}`}
            type="range"
            min={0}
            max={sizes.length - 1}
            step={1}
            value={sizes.indexOf(value)}
            aria-label={label}
            aria-valuetext={shown}
            onChange={(event) => onChange(sizes[event.target.valueAsNumber])}
          />
        </span>
      </label>
    );
  };
  return (
    <div className="search-panel-field maps-dimensions" role="group" aria-label={t("maps.view.dimensions")}>
      <div className="maps-dimension-sliders">
        {dimension(t("maps.view.width"), width, onWidth)}
        {dimension(t("maps.view.height"), height, onHeight)}
      </div>
    </div>
  );
}

export function MapSlotBounds({
  low, high, onLow, onHigh, validateOrder = false, errorMessage,
}: {
  low: number | null;
  high: number | null;
  onLow: (value: number | null) => void;
  onHigh: (value: number | null) => void;
  validateOrder?: boolean;
  errorMessage?: string;
}) {
  const { t } = useTranslation();
  return <NumberRangeFields label={t("maps.view.playerSlots")} lowLabel={t("maps.view.slots.min")} highLabel={t("maps.view.slots.max")} low={low} high={high} min={1} max={16} onLow={onLow} onHigh={onHigh} constrainOrder={validateOrder} errorMessage={errorMessage} />;
}
