/* Briven site: runs before the first paint, on every page.

   It tells the stylesheet a few things with classes on <html>: that scripts
   are on (`js`), that the visitor has not asked for reduced motion
   (`motion`), that this page has the demo (`demo-on`, on the home page), and
   that the intro has not been seen in this browser (`intro-on`, on the home
   page). The stylesheet hides a few things under those classes so that
   main.js and home.js can bring them in.

   If main.js has not started after four seconds, the classes are taken away
   again and the page shows as it is written. The same holds for the demo if
   home.js has not started. */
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
    // The one thing this site stores: that the visitor has been here, so
    // that the intro on the home page plays once.
    seen = window.localStorage.getItem('briven:intro') === '1';
    window.localStorage.setItem('briven:intro', '1');
  } catch (error) {
    // Storage is blocked, so the intro could never be skipped: do not play it.
    seen = true;
  }
  if (home && !seen) {
    root.classList.add('intro-on');
  }
})();
