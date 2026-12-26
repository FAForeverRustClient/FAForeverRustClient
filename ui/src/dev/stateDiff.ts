// What an update changed, as a list of paths. Whole slices arrive as fresh
// objects even when one field moved, so this compares values and skips what is
// the same object on both sides.

export interface StateChange {
  path: string;
  before: string;
  after: string;
}

function preview(value: unknown): string {
  if (value === undefined) return "(absent)";
  if (Array.isArray(value)) return `[${value.length}]`;
  const text = JSON.stringify(value);
  return text.length > 80 ? `${text.slice(0, 79)}\u2026` : text;
}

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;

/** The first `limit` changes between two states, deepest path each. */
export function stateChanges(before: unknown, after: unknown, limit = 100): StateChange[] {
  const found: StateChange[] = [];
  const visit = (left: unknown, right: unknown, path: string): void => {
    if (found.length >= limit || Object.is(left, right)) return;
    if (!isObject(left) || !isObject(right) || Array.isArray(left) !== Array.isArray(right)) {
      found.push({ path, before: preview(left), after: preview(right) });
      return;
    }
    if (Array.isArray(left) && Array.isArray(right) && left.length !== right.length) {
      found.push({ path: `${path}.length`, before: String(left.length), after: String(right.length) });
    }
    for (const key of new Set([...Object.keys(left), ...Object.keys(right)])) {
      const step = Array.isArray(left) ? `${path}[${key}]` : path === "" ? key : `${path}.${key}`;
      visit(left[key], right[key], step);
    }
  };
  visit(before, after, "");
  return found;
}
