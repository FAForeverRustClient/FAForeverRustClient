// Settings: a sidebar of sections, one section on the page.
//
// The shape every desktop client uses for this, because a settings tab is a
// place people come to do one thing and leave: find the row, change it, go
// back to the game. So the sidebar lists plain names with an icon, the tab
// opens on a section rather than on a table of contents (the one last open,
// which is the first on a fresh start), and the page is a heading and its
// panels, nothing above the heading.
//
// Every section stays mounted and all but one are hidden, which is not a
// detail: it is what lets the search read the rows that rendered rather than
// a list maintained beside them (see `settingsSearch`), and it costs no more
// than a single long page, which rendered every section at all times anyway.

import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";

import { EmptyState } from "../../design-system/EmptyState";
import { Icon } from "../../design-system/Icon";
import { useTranslation } from "../../i18n/useTranslation";
import { ipc } from "../../ipc/client";
import { useAppStore } from "../../store/store";
import { GROUP_START, SECTIONS, SECTION_ORDER, type SectionKey } from "./sections";
import { SettingsSectionScope, useSettingsIndexEntry } from "./SettingControls";
import {
  clearSettingsRequest,
  pendingSettingsRequest,
  subscribeToSettingsRequest,
} from "./settingsNavigation";
import {
  sectionMatches, matchesSetting,
  settingsIndexRevision,
  subscribeToSettingsIndex,
} from "./settingsSearch";
import "./settings.css";

/**
 * A section's search words, which are indexed and never drawn.
 *
 * These carry the terms people type that no label on the page uses: "fps",
 * "nickname", "vault". Drawing them would be a paragraph of keyword soup under
 * every heading, so they are contributed to the index and nothing else.
 */
function SectionKeywords({ text }: { text: string }) {
  useSettingsIndexEntry(text);
  return null;
}

/**
 * The open section is the backend's, like the Play tab's mode, so it survives
 * the tab unmounting: someone going back and forth between a game setting and
 * the lobby returns to the page they were on, not to General every time.
 */
const setActive = (section: SectionKey) =>
  ipc.send({ kind: "Nav", command: { type: "selectSettingsSection", payload: { section } } });

export function SettingsView() {
  const { t } = useTranslation();
  const active = useAppStore((state) => state.state.nav.settingsSection);
  const [search, setSearch] = useState("");
  const query = search.trim();
  const pageRef = useRef<HTMLDivElement>(null);

  // The index fills in as rows mount, so the match set has to be recomputed
  // when it changes and not only when the query does.
  const revision = useSyncExternalStore(subscribeToSettingsIndex, settingsIndexRevision);
  const matches = useMemo(
    () => new Set(SECTION_ORDER.filter((key) => sectionMatches(key, query))),
    // `revision` is the dependency that matters; it is not read in the body.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [query, revision],
  );

  const nothingFound = query !== "" && matches.size === 0;

  // A search that excludes the section you are looking at would leave you
  // reading a page the sidebar says has no matches, so move to the first one
  // that does.
  useEffect(() => {
    if (!query || matches.has(active)) return;
    const first = SECTION_ORDER.find((key) => matches.has(key));
    if (first) setActive(first);
  }, [query, matches, active]);

  // Each section is its own page, so it starts at the top like one.
  useEffect(() => {
    pageRef.current?.scrollTo({ top: 0 });
  }, [active]);

  // Keep the actual controls mounted. Jump only when the search changes,
  // so a preference update cannot scroll the user away from a control.
  useEffect(() => {
    const page = pageRef.current?.querySelector<HTMLElement>(".settings-page:not([hidden])");
    if (!page || !query) return;
    const rows = [...page.querySelectorAll<HTMLElement>(
      ".setting-row, .setting-block, .companion-field, .settings-event-channels, .settings-group-title, .settings-subheading, summary",
    )];
    const opened: HTMLDetailsElement[] = [];
    const hits = rows.filter(row => matchesSetting(row.textContent ?? "", query));
    for (const hit of hits) {
      hit.classList.add("settings-hit");
      for (let parent = hit.closest("details"); parent; parent = parent.parentElement?.closest("details") ?? null) {
        if (!parent.open) {
          opened.push(parent);
          parent.open = true;
        }
      }
    }
    const target = hits.find(row => matchesSetting(row.querySelector(".setting-label, .companion-field-label")?.textContent ?? "", query)) ?? hits[0];
    if (target) target.scrollIntoView?.({ block: "nearest" });
    else pageRef.current?.scrollTo({ top: 0 });
    return () => {
      for (const hit of hits) hit.classList.remove("settings-hit");
      // A partial query can match several folds. Restore only those opened
      // by the search, leaving the player's own expanded groups alone.
      for (const fold of opened) fold.open = false;
    };
  }, [active, query, nothingFound]);

  // A notification that sends you into Settings names the section it meant.
  // Consumed here rather than acted on by the sender, because the sender has
  // navigated to the tab and this component may not have existed yet.
  const requested = useSyncExternalStore(subscribeToSettingsRequest, pendingSettingsRequest);
  useEffect(() => {
    if (!requested) return;
    setActive(requested);
    pageRef.current?.scrollTo({ top: 0 });
    setSearch("");
    clearSettingsRequest();
  }, [requested]);

  return (
    <div className="settings-view">
      <nav className="settings-sidebar" aria-label={t("settings.sections.aria")}>
        <div className="settings-sidebar-head">
          <h2 className="view-title">{t("settings.title")}</h2>
          <label className="settings-search-field">
            <Icon name="search" size={15} />
            <input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder={t("settings.search.placeholder")}
              aria-label={t("settings.search.placeholder")}
            />
            {search && (
              <button
                type="button"
                aria-label={t("settings.search.clearAria")}
                title={t("settings.search.clearTitle")}
                onClick={() => setSearch("")}
              >
                <Icon name="close" size={14} />
              </button>
            )}
          </label>
          {/* Only while searching: the count is the answer to "did that
              find anything", and it has no answer to give otherwise. */}
          {query && (
            <p className="settings-search-count muted" aria-live="polite">
              {t("settings.search.sectionMatches", { count: matches.size })}
            </p>
          )}
        </div>

        <ul className="settings-sidebar-list">
          {SECTION_ORDER.map((key) => {
            const section = SECTIONS[key];
            const group = GROUP_START[key];
            // Dimmed rather than removed: a list that reorders itself while
            // somebody types loses the shape they were navigating by.
            const dimmed = query !== "" && !matches.has(key);
            return (
              <li key={key}>
                {group && <div className="settings-category">{t(group)}</div>}
                <button
                  type="button"
                  className={`settings-sidebar-item${active === key ? " is-active" : ""}${dimmed ? " is-dimmed" : ""}`}
                  aria-current={active === key ? "page" : undefined}
                  onClick={() => { if (dimmed) setSearch(""); setActive(key); }}
                >
                  <Icon name={section.icon} size={16} />
                  <span className="settings-sidebar-name">{t(section.title)}</span>
                </button>
              </li>
            );
          })}
        </ul>
      </nav>

      <div className="settings-page-scroll" ref={pageRef}>
        {/* A search that finds nothing says so, in place of the page. The
            section that was open used to stay on screen, which read as the
            search having matched it. */}
        {nothingFound && (
          <EmptyState icon="search" title={t("settings.search.empty", { query })} />
        )}
        {SECTION_ORDER.map((key) => {
          const section = SECTIONS[key];
          // Hidden, never unmounted: the search reads the rows that rendered.
          return (
            <div className="settings-page" key={key} hidden={nothingFound || active !== key}>
              <header className="settings-page-head">
                <h3 className="settings-page-title">{t(section.title)}</h3>
                <p className="muted">{t(section.description)}</p>
              </header>
              <SettingsSectionScope section={key}>
                <SectionKeywords text={t(section.title)} />
                <SectionKeywords text={t(section.description)} />
                <SectionKeywords text={t(section.keywords)} />
                {section.panels.map((Panel, index) => (
                  <Panel key={index} />
                ))}
              </SettingsSectionScope>
              <p className="settings-save-note muted">{t("settings.category.saving")}</p>
            </div>
          );
        })}
      </div>
    </div>
  );
}
