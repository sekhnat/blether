// Maths rendering with KaTeX, loaded on first use only (a separate chunk with its CSS and
// fonts): with "Render maths" off, nothing of it is fetched.

type Katex = typeof import('katex').default;
let katex: Promise<Katex> | null = null;

function load(): Promise<Katex> {
  // A failed load (the chunk not fetched) is tried again next time, not kept.
  katex ??= Promise.all([import('katex'), import('katex/dist/katex.min.css')]).then(
    ([k]) => k.default,
    (e) => {
      katex = null;
      throw e;
    },
  );
  return katex;
}

/**
 * HTML for a formula. Hostile input cannot run code or stall rendering: no `\href`/`\url`
 * or other trusted commands, size and macro-expansion limits, errors shown inline.
 */
export async function renderMath(tex: string, display: boolean): Promise<string> {
  const k = await load();
  return k.renderToString(tex, {
    displayMode: display,
    throwOnError: false,
    trust: false,
    strict: 'ignore',
    maxSize: 10,
    maxExpand: 200,
    output: 'htmlAndMathml',
  });
}
