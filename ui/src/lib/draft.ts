// A copy of settings edited in a dialog while the settings can also change elsewhere (a
// shortcut, another window, Android's quick settings): each side's changes are kept, field by
// field, and the copy never shares an object with the settings it came from.

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** A deep copy (settings are JSON; through JSON, as structuredClone refuses Svelte's state
 *  proxies). */
export function copy<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

/** The fields whose values differ. */
export function changedKeys<T extends object>(a: T, b: T): (keyof T)[] {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)] as (keyof T)[]);
  return [...keys].filter((k) => !same(a[k], b[k]));
}

/** What to save: the settings as they are `now`, with the fields edited in the dialog (`mine`
 *  differing from `base`, what the dialog last had from the settings). */
export function withEdits<T extends object>(now: T, mine: T, base: T): T {
  const next = { ...now };
  for (const k of changedKeys(base, mine)) next[k] = copy(mine[k]);
  return next;
}

/** The dialog's copy after the settings changed elsewhere (`base` → `now`): those fields
 *  take the new values, unless the dialog has its own edit of them. */
export function adopt<T extends object>(mine: T, base: T, now: T): T {
  const next = { ...mine };
  for (const k of changedKeys(base, now)) if (same(mine[k], base[k])) next[k] = copy(now[k]);
  return next;
}
