// Helpers of the sections that manage a connected WeeChat (Settings → Filters, Ignores…).

/** A mask as typed, when WeeChat's regular expression was made from one with wildcards
 *  (`^spam.*$` → `spam*`, `^b@example\.org$` → `b@example.org`); null for a real regular
 *  expression. */
export function wildcardMask(regex: string): string | null {
  if (!regex.startsWith('^') || !regex.endsWith('$') || regex.length < 2) return null;
  const inner = regex.slice(1, -1);
  let out = '';
  for (let i = 0; i < inner.length; i++) {
    const c = inner[i];
    if (c === '.' && inner[i + 1] === '*') {
      out += '*';
      i++;
    } else if (c === '\\') {
      if (i + 1 >= inner.length) return null;
      out += inner[++i];
    } else if ('^$.+?()[]{}|'.includes(c)) {
      return null;
    } else {
      out += c;
    }
  }
  return out;
}

/** Where an ignore (or anything set per network and channel) applies, in words. */
export function scopeText(server: string, channel: string): string {
  const anyServer = !server || server === '*';
  const anyChannel = !channel || channel === '*';
  if (anyServer && anyChannel) return 'everywhere';
  if (anyChannel) return `on ${server}`;
  return anyServer ? `in ${channel}` : `in ${channel} on ${server}`;
}
