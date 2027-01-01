import { useCallback, useLayoutEffect, useRef } from "react";

/** One trailing search per burst of explicit filter edits. A manual action,
 * navigation or unmount cancels it; rendering/hydration alone never starts it. */
export function useDebouncedSearch(apply: () => void) {
  const latest = useRef(apply);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useLayoutEffect(() => { latest.current = apply; }, [apply]);
  const cancel = useCallback(() => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
  }, []);
  const schedule = useCallback(() => {
    cancel();
    timer.current = setTimeout(() => {
      timer.current = null;
      latest.current();
    }, 1000);
  }, [cancel]);
  useLayoutEffect(() => cancel, [cancel]);
  return { schedule, cancel };
}

/** A date can be open at either end; both supplied bounds must be ordered. */
export function dateRangeInvalid(from: string, to: string): boolean {
  return Boolean(from && to && from > to);
}

/** Partial regional date/number text can be held by the field without changing
 * the query yet. Never send that previous value while the edit is incomplete. */
export function hasIncompleteSearchDraft(form: HTMLFormElement | null): boolean {
  return Boolean(form?.querySelector('[data-search-draft-invalid="true"], input:invalid'));
}
