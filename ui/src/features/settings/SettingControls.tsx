import { createContext, useContext, useEffect, useId, useRef, useState } from "react";
import type { CSSProperties, ReactNode, SyntheticEvent } from "react";
import { createPortal } from "react-dom";

import { Icon } from "../../design-system/Icon";
import { Switch } from "../../design-system/Switch";
import { useOverlayLayer } from "../../design-system/useOverlayLayer";
import { addSettingsIndexEntry, removeSettingsIndexEntry } from "./settingsSearch";

/**
 * Which section the rows below belong to.
 *
 * Supplied by the settings shell around each section's panels, so a row does
 * not have to be told, and a panel that moves between sections carries its
 * rows' search entries with it without anybody editing a list.
 */
const SectionContext = createContext<string>("");

export function SettingsSectionScope({
  section,
  children,
}: {
  section: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  // The choices inside a dropdown are words people search for too ("pioneer"
  // finds the ICE adapter picker, whose label says only "ICE adapter"), and
  // no row passes them to the index. They are read off the rendered options
  // rather than listed a second time, for the reason at the top of
  // `settingsSearch`, and read again whenever the section's markup changes,
  // so a language switch or a list that loads late is picked up. Only a
  // difference touches the index, so typing elsewhere in the tab is cheap.
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    let indexed: string[] = [];
    const sync = () => {
      const next = [...new Set(
        [...root.querySelectorAll("option")]
          .map((option) => option.textContent?.trim() ?? "")
          .filter(Boolean),
      )];
      for (const phrase of indexed) if (!next.includes(phrase)) removeSettingsIndexEntry(section, phrase);
      for (const phrase of next) if (!indexed.includes(phrase)) addSettingsIndexEntry(section, phrase);
      indexed = next;
    };
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(root, { childList: true, subtree: true, characterData: true });
    return () => {
      observer.disconnect();
      for (const phrase of indexed) removeSettingsIndexEntry(section, phrase);
    };
  }, [section]);
  return (
    <SectionContext.Provider value={section}>
      <div ref={ref} className="settings-section-scope">{children}</div>
    </SectionContext.Provider>
  );
}

/**
 * Contribute this row's own words to the settings search.
 *
 * Called by every row that carries a label, which is what keeps the index and
 * the screen the same list. Exported because a few blocks build their copy
 * themselves rather than going through [`SettingRow`].
 */
export function useSettingsIndexEntry(...text: (ReactNode | undefined)[]): void {
  // Only strings are indexable, and only strings are ever passed here in
  // practice: a label built out of elements has no text this can read, and
  // guessing at one would index markup.
  const phrases = text.filter((value): value is string => typeof value === "string");
  // Joined into one string so the effect below has a stable dependency: an
  // array literal is a new value on every render and would re-register every
  // row on every keystroke elsewhere in the tab. A newline is a safe separator
  // because no label or hint contains one.
  const key = phrases.join("\n");
  const section = useContext(SectionContext);
  useEffect(() => {
    if (!section) return;
    const parts = key.split("\n").filter(Boolean);
    for (const phrase of parts) addSettingsIndexEntry(section, phrase);
    return () => {
      for (const phrase of parts) removeSettingsIndexEntry(section, phrase);
    };
  }, [section, key]);
}

/** Only the info button opens the hint. A portal keeps it clear of the scroll pane. */
export function SettingHint({ label, hint }: { label: string; hint: string }) {
  useSettingsIndexEntry(hint);
  const id = useId();
  const [position, setPosition] = useState<CSSProperties | null>(null);
  const hide = () => setPosition(null);
  const show = ({ currentTarget }: SyntheticEvent<HTMLButtonElement>) => {
    const rect = currentTarget.getBoundingClientRect();
    const left = Math.max(12, rect.left - 12);
    setPosition({
      left,
      // Shift only the part that would overflow, using the rendered text width.
      transform: `translateX(min(0px, calc(100vw - ${left + 12}px - 100%)))`,
      ...(rect.bottom < window.innerHeight / 2
        ? { top: rect.bottom + 6 }
        : { bottom: window.innerHeight - rect.top + 6 }),
    });
  };

  // A layer of its own, so Escape closes the hint and nothing else: not the
  // dialog under it, and not the page when Escape is also the back key.
  useOverlayLayer(position !== null, hide);
  useEffect(() => {
    if (!position) return;
    window.addEventListener("scroll", hide, true);
    window.addEventListener("resize", hide);
    return () => {
      window.removeEventListener("scroll", hide, true);
      window.removeEventListener("resize", hide);
    };
  }, [position]);

  return (
    <>
      <button
        type="button"
        className="setting-hint-icon"
        aria-label={`ⓘ ${label}`}
        aria-describedby={position ? id : undefined}
        onMouseEnter={show}
        onMouseLeave={hide}
        onFocus={show}
        onBlur={hide}
        // Inside a disclosure summary, help must not toggle the table.
        onClickCapture={(event) => {
          event.preventDefault();
          show(event);
        }}
      >
        <Icon name="info" size={14} />
      </button>
      {position && createPortal(
        <span id={id} role="tooltip" className="setting-hint" style={position}>{hint}</span>,
        document.body,
      )}
    </>
  );
}

export function SettingLabel({ label, hint }: { label: string; hint: string }) {
  useSettingsIndexEntry(label);
  return <span className="setting-label">{label}<SettingHint label={label} hint={hint} /></span>;
}

/**
 * A group of related rows on a settings page: a short heading over one
 * surface that holds the rows, divided by hairlines.
 *
 * A page is read by finding the group first and the row second, so thirty
 * settings become five or six things to look at rather than thirty. The first
 * group of a page usually goes without a title: the page heading already says
 * what it is about, and repeating it under itself would be noise.
 */
export function SettingsGroup({ title, hint, children }: { title?: string; hint?: string; children: ReactNode }) {
  useSettingsIndexEntry(title);
  const id = useId();
  return (
    <section className="settings-group" aria-labelledby={title ? id : undefined}>
      {title && (
        <h4 className="settings-group-title" id={id} aria-label={title}>
          {title}{hint && <SettingHint label={title} hint={hint} />}
        </h4>
      )}
      <div className="settings-group-body">{children}</div>
    </section>
  );
}

export function SettingRow({
  label,
  hint,
  detail,
  warning,
  className,
  badge,
  children,
}: {
  label: string;
  /**
   * Only for what the label and the control do not already say: a limit, a
   * default, an edge case (#306). A self-explanatory setting has none, and
   * the settings search then finds its row by the label alone.
   */
  hint?: string;
  /** Keep current values and status visible below the label. */
  detail?: string;
  /**
   * What the current choice costs, under the label, in the warning colour:
   * there only while it applies, and kept out of the settings search, which
   * should not find a row by a sentence that comes and goes.
   */
  warning?: ReactNode;
  className?: string;
  badge?: ReactNode;
  children: ReactNode;
}) {
  useSettingsIndexEntry(label, detail);
  return (
    <div className={`setting-row${className ? ` ${className}` : ""}`}>
      <div className="setting-copy">
        <span className="setting-label">
          {label}
          {badge}
          {hint && <SettingHint label={label} hint={hint} />}
        </span>
        {detail && <span className="muted">{detail}</span>}
        {warning && (
          <span className="setting-warning" role="status">
            <Icon name="alert" size={14} />
            <span>{warning}</span>
          </span>
        )}
      </div>
      <div className="setting-control">{children}</div>
    </div>
  );
}

export function SettingsSwitch({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return <Switch checked={checked} onChange={onChange} label={label} disabled={disabled} />;
}
