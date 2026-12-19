// The looks besides Cyber (built in, with System, Light and Dark in app.css): each one's style
// sheet, and the fonts the looks use, load the first time it is chosen, so that a start in
// another look (and Android's WebView) parses only its own.
const SHEETS: Record<string, () => Promise<unknown>> = {
  river: () => import('./river.css'),
  constellation: () => import('./constellation.css'),
  console: () => import('./console.css'),
  threads: () => import('./threads.css'),
  riso: () => import('./riso.css'),
  abyss: () => import('./abyss.css'),
  concrete: () => import('./concrete.css'),
  ember: () => import('./ember.css'),
};

let fonts: Promise<unknown> | null = null;
const loading = new Map<string, Promise<void>>();

/** Load a look's style sheet (and the looks' fonts), once; settles when they apply. A sheet that
 *  fails to load is asked for again next time. */
export function loadLook(id: string): Promise<void> {
  const sheet = Object.hasOwn(SHEETS, id) ? SHEETS[id] : undefined;
  if (!sheet) return Promise.resolve();
  let done = loading.get(id);
  if (!done) {
    fonts ??= import('./fonts.css');
    done = Promise.all([fonts, sheet()]).then(
      () => {},
      (e) => {
        loading.delete(id);
        fonts = null;
        throw e;
      },
    );
    loading.set(id, done);
  }
  return done;
}
