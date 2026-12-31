import { useSyncExternalStore } from "react";

// The same condition `mobile.css` lays the phone screens out under: a phone
// held upright is narrow, one held sideways is short.
const NARROW = "(max-width: 900px), (max-height: 500px)";

function isNarrow(): boolean {
  return window.matchMedia?.(NARROW).matches ?? false;
}

function subscribe(onChange: () => void): () => void {
  const query = window.matchMedia?.(NARROW);
  query?.addEventListener("change", onChange);
  return () => query?.removeEventListener("change", onChange);
}

/** Whether the client is drawn on a phone-sized screen. */
export function useNarrowScreen(): boolean {
  return useSyncExternalStore(subscribe, isNarrow, () => false);
}

/**
 * Bring the details of what was just chosen on screen, on a phone.
 *
 * They stand beside the list on a wide screen. On a phone they are under the
 * whole of it, where a tap on a card looked as though it had done nothing.
 */
export function revealDetails(selector: string): void {
  if (!isNarrow()) return;
  // After the choice has been drawn: the panel may not be there before it.
  requestAnimationFrame(() => {
    document.querySelector(selector)?.scrollIntoView({ block: "start" });
  });
}
