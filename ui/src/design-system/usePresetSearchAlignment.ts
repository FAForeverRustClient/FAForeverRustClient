import { useLayoutEffect, type RefObject } from "react";

/** Align two compact search fields and the submit button with the final scope tab. */
export function usePresetSearchAlignment(allButton: RefObject<HTMLButtonElement>, locale: string, playerId: number | null, prefix: "maps" | "mods") {
  // The preset labels translate to very different natural widths. Measure
  // their rendered right edge rather than guessing a locale-specific width;
  // the search button and the preset buttons themselves never resize.
  useLayoutEffect(() => {
    const all = allButton.current;
    const panel = all?.closest("form");
    const query = panel?.querySelector<HTMLElement>(".search-panel-query");
    const submit = query?.querySelector<HTMLButtonElement>(".search-panel-submit");
    const first = all?.parentElement?.querySelector<HTMLButtonElement>("button");
    const actions = panel?.querySelector<HTMLElement>(".search-panel-actions");
    if (!all || !panel || !query || !submit || !first || !actions) return;

    const align = () => {
      const tabs = all.getBoundingClientRect();
      const left = query.getBoundingClientRect().left;
      const gap = Number.parseFloat(getComputedStyle(query).columnGap) || 0;
      const fields = tabs.right - left - submit.getBoundingClientRect().width - 2 * gap;
      // If the presets wrap, are hidden, or won't leave edit room, let the
      // normal compact search widths and wrapping take over.
      const fit = tabs.width > 0 && Math.abs(tabs.top - first.getBoundingClientRect().top) < 1
        && fields >= 215 && fields <= 420
        && tabs.right + gap + actions.getBoundingClientRect().width <= panel.getBoundingClientRect().right;
      const name = Math.round(fields * 150 / 262);
      const widths = fit ? [`${name}px`, `${fields - name}px`] : ["", ""];
      [`--${prefix}-query-name-width`, `--${prefix}-query-author-width`].forEach((key, index) => {
        if (panel.style.getPropertyValue(key) !== widths[index]) panel.style.setProperty(key, widths[index]);
      });
    };

    align();
    const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver(align) : null;
    [panel, submit, ...all.parentElement!.querySelectorAll("button")].forEach((element) => observer?.observe(element));
    window.addEventListener("resize", align);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", align);
      panel.style.removeProperty(`--${prefix}-query-name-width`);
      panel.style.removeProperty(`--${prefix}-query-author-width`);
    };
  }, [locale, playerId, allButton, prefix]);
}
