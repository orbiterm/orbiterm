// A theme's own stylesheet (<link data-theme-css="its id, or several" media="not all">) counts only while that theme is on: every rule of it
// would otherwise be tried on every element under all the other themes too. Runs in <head>, before the page's first frame.
(() => {
  const pick = () => {
    const id = getComputedStyle(document.documentElement).getPropertyValue('--theme-id').trim();
    for (const l of document.querySelectorAll('link[data-theme-css]')) {
      const media = l.dataset.themeCss.split(' ').includes(id) ? 'all' : 'not all';
      if (l.media !== media) l.media = media;
    }
  };
  pick();
  addEventListener('DOMContentLoaded', pick);
  addEventListener('themechange', pick);
})();
