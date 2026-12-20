/* Briven site: runs before the first paint, on every page.

   It sets classes on <html> for the stylesheet: `js` (scripts are on),
   `motion` (no reduced motion asked for), and on the home page `demo-on`
   and `intro-on` (the intro has not been seen in this browser; a key, a
   click, a tap or a scroll ends it at once). If main.js, or home.js for the
   demo, has not started after four seconds, the classes are taken away
   again and the page shows as it is written. `is-stuck` says that the
   page is not at its top, so the bar has its backing from the first paint. */
(function () {
  'use strict';

  var root = document.documentElement;
  var home = root.getAttribute('data-page') === 'home';
  var reduce = true;
  var seen = true;

  root.classList.add('js');
  if (home) {
    root.classList.add('demo-on');
  }
  window.setTimeout(function () {
    if (!root.classList.contains('live')) {
      root.classList.remove('js', 'motion', 'demo-on', 'intro-on');
    } else if (!root.classList.contains('staged')) {
      root.classList.remove('demo-on');
    }
  }, 4000);
  function stick() {
    root.classList.toggle('is-stuck', window.scrollY > 12);
  }
  stick();
  window.addEventListener('scroll', stick, { passive: true });

  try {
    reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  } catch (error) {
    reduce = true;
  }
  if (reduce) {
    return;
  }

  root.classList.add('motion');
  try {
    // One of the three notes this site keeps (main.js keeps the others,
    // for the visit): that the visitor has been here, so that the intro on
    // the home page plays once.
    seen = window.localStorage.getItem('briven:intro') === '1';
    window.localStorage.setItem('briven:intro', '1');
  } catch (error) {
    // Storage is blocked, so the intro could never be skipped: do not play it.
    seen = true;
  }
  if (home && !seen) {
    root.classList.add('intro-on');
    ['keydown', 'pointerdown', 'wheel', 'touchstart', 'scroll'].forEach(function (name) {
      window.addEventListener(
        name,
        function () {
          root.classList.remove('intro-on');
        },
        { once: true, passive: true, capture: true }
      );
    });
  }
})();
