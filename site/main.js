/* Briven site: what every page shares. No library is needed here.

   Everything a visitor can read is written in the pages. This file opens and
   closes the menu, brings sections in as they are reached, leans cards
   toward the pointer, moves layers at their own speed, runs the walk on the
   "How it works" page, and makes tabs and copy buttons work.

   Motion changes only transform and opacity (see DESIGN.md). With reduced
   motion, or when this file starts late, nothing is hidden or animated, and
   the menu, the tabs and the copy buttons still work. */
(function () {
  'use strict';

  var root = document.documentElement;

  function all(selector, scope) {
    return Array.prototype.slice.call((scope || document).querySelectorAll(selector));
  }

  function one(selector, scope) {
    return (scope || document).querySelector(selector);
  }

  function make(tag, name) {
    var element = document.createElement(tag);
    if (name) {
      element.className = name;
    }
    return element;
  }

  function decoration(name) {
    var element = make('span', name);
    element.setAttribute('aria-hidden', 'true');
    return element;
  }

  function matches(query) {
    return window.matchMedia(query).matches;
  }

  function later(fn, wait) {
    var timer = 0;
    return function () {
      window.clearTimeout(timer);
      timer = window.setTimeout(fn, wait);
    };
  }

  function clamp(value, low, high) {
    return Math.max(low, Math.min(high, value));
  }

  var reduce = matches('(prefers-reduced-motion: reduce)');
  // boot.js takes `motion` away when this file starts late. The page has then
  // been shown as it is written, and nothing may hide it again.
  var animate = !reduce && root.classList.contains('motion');
  var fine = matches('(hover: hover) and (pointer: fine)');

  /* One frame per scroll or resize, shared by everything that follows the
     scroll position. Each watcher reads first and writes after. */
  var watchers = [];
  var queued = false;
  var moved = 0;

  function frame() {
    var y = window.scrollY;
    var height = window.innerHeight;
    queued = false;
    watchers.forEach(function (watcher) {
      watcher(y, height);
    });
  }

  function request() {
    moved += 1;
    if (!queued) {
      queued = true;
      window.requestAnimationFrame(frame);
    }
  }

  function onScroll(watcher) {
    watchers.push(watcher);
  }

  function whenSeen(elements, fn, margin) {
    if (!('IntersectionObserver' in window)) {
      elements.forEach(fn);
      return;
    }
    var watch = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (entry.isIntersecting) {
            watch.unobserve(entry.target);
            fn(entry.target);
          }
        });
      },
      { rootMargin: margin || '0px 0px -12% 0px', threshold: 0.01 }
    );
    elements.forEach(function (element) {
      watch.observe(element);
    });
  }

  /* Navigation: the bar gets its background once the page has moved, and
     below 1024 px the links are a sheet behind a button. */
  function navigation() {
    var header = one('.nav');
    var toggle = one('.menu-toggle');
    var links = all('.nav-links a');
    var rest = all('.skip, main, footer');
    var open = false;

    onScroll(function (y) {
      header.classList.toggle('is-stuck', y > 12);
    });

    function setOpen(next) {
      if (next === open) {
        return;
      }
      open = next;
      toggle.setAttribute('aria-expanded', String(open));
      root.classList.toggle('menu-open', open);
      rest.forEach(function (element) {
        element.inert = open;
      });
      if (open) {
        header.classList.remove('is-closing');
        header.classList.add('is-open');
        // The sheet covers the page, and its links stand before the button
        // in the document: the next thing for a keyboard or a screen reader
        // is the first of them.
        links[0].focus({ preventScroll: true });
      } else {
        // Focus does not stay on a link that is about to be hidden.
        if (links.indexOf(document.activeElement) !== -1 && toggle.offsetParent) {
          toggle.focus({ preventScroll: true });
        }
        if (animate) {
          header.classList.add('is-closing');
          window.setTimeout(function () {
            if (!open) {
              header.classList.remove('is-open', 'is-closing');
            }
          }, 240);
        } else {
          header.classList.remove('is-open');
        }
      }
      document.dispatchEvent(new CustomEvent('briven:menu', { detail: { open: open } }));
    }

    toggle.addEventListener('click', function () {
      setOpen(!open);
    });
    links.forEach(function (link) {
      link.addEventListener('click', function () {
        setOpen(false);
      });
    });
    document.addEventListener('keydown', function (event) {
      if (event.key === 'Escape' && open) {
        setOpen(false);
        toggle.focus();
      }
    });
    window.matchMedia('(min-width: 64em)').addEventListener('change', function () {
      setOpen(false);
    });
  }

  /* Sections come in as they are reached. A heading without written lines
     becomes one line that rises. */
  function reveals() {
    all('[data-reveal="lines"]').forEach(function (heading) {
      if (one('.line', heading)) {
        return;
      }
      var line = make('span', 'line');
      var inner = make('span', 'rise');
      while (heading.firstChild) {
        inner.appendChild(heading.firstChild);
      }
      line.appendChild(inner);
      heading.appendChild(line);
    });
    whenSeen(all('[data-reveal]'), function (element) {
      element.classList.add('is-in');
    });
    // What takes focus is shown at once. The Tab key can bring a link or a
    // button to the lower edge of the window, where its block has not come
    // in yet.
    document.addEventListener('focusin', function (event) {
      var block = event.target.closest('[data-reveal]:not(.is-in)');
      while (block) {
        block.classList.add('is-in');
        block = block.parentElement.closest('[data-reveal]:not(.is-in)');
      }
    });
  }

  /* Cards lean toward the pointer, and a light follows it. The hero object
     of a page leans with the pointer anywhere in that hero. */
  function tilt() {
    function lean(area, target, most) {
      var box = null;
      var seen = -1;

      area.addEventListener('pointermove', function (event) {
        if (event.pointerType !== 'mouse') {
          return;
        }
        if (!box || seen !== moved) {
          box = area.getBoundingClientRect();
          seen = moved;
        }
        var x = clamp((event.clientX - box.left) / box.width, 0, 1);
        var y = clamp((event.clientY - box.top) / box.height, 0, 1);
        target.classList.add('is-tilting');
        target.style.setProperty('--ry', ((0.5 - x) * 2 * most).toFixed(2) + 'deg');
        target.style.setProperty('--rx', ((y - 0.5) * 2 * most).toFixed(2) + 'deg');
        if (area === target) {
          target.style.setProperty('--gx', (x * box.width).toFixed(1) + 'px');
          target.style.setProperty('--gy', (y * box.height).toFixed(1) + 'px');
        }
      });
      area.addEventListener('pointerleave', function () {
        box = null;
        target.classList.remove('is-tilting');
        target.style.removeProperty('--rx');
        target.style.removeProperty('--ry');
      });
    }

    all('.tilt').forEach(function (card) {
      lean(card, card, Number(card.getAttribute('data-tilt')) || 7);
    });
    all('.object').forEach(function (object) {
      lean(object.closest('.page-hero') || object, object, 6);
    });
  }

  /* Layers move at their own share of the scroll distance, so that a
     section reads as stacked in space. */
  function parallax() {
    var layers = all('[data-depth]').map(function (element) {
      return { element: element, depth: Number(element.getAttribute('data-depth')) || 0, near: false };
    });
    if (!layers.length || !('IntersectionObserver' in window)) {
      return;
    }
    var watch = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          layers.forEach(function (layer) {
            if (layer.element.parentNode === entry.target) {
              layer.near = entry.isIntersecting;
            }
          });
        });
        request();
      },
      { rootMargin: '20% 0px 20% 0px' }
    );
    layers.forEach(function (layer) {
      watch.observe(layer.element.parentNode);
    });
    onScroll(function (y, height) {
      var shifts = layers.map(function (layer) {
        if (!layer.near) {
          return null;
        }
        var box = layer.element.parentNode.getBoundingClientRect();
        return (box.top + box.height / 2 - height / 2) * layer.depth;
      });
      layers.forEach(function (layer, index) {
        if (shifts[index] !== null) {
          layer.element.style.setProperty('--py', shifts[index].toFixed(1) + 'px');
        }
      });
    });
  }

  // The line at the top of the window.
  function progress() {
    var bar = decoration('progress');
    document.body.appendChild(bar);
    onScroll(function (y, height) {
      var room = document.documentElement.scrollHeight - height;
      bar.style.transform = 'scaleX(' + (room > 0 ? clamp(y / room, 0, 1) : 0).toFixed(4) + ')';
    });
  }

  /* The walk on "How it works": on a wide, tall window the four stations
     stand one behind the other and the scroll position moves the camera from
     one to the next. Everywhere else they are a column.

     The camera always rests at a station: --p is a whole number. Past the
     middle between two stations it jumps to the next one, and the
     stylesheet's transition makes the move, so no scroll position leaves two
     stations half shown. Scrolling through a station's stretch moves only
     what is behind it (--lean) and the floor (--along). */
  function walk() {
    var section = one('.walk');
    if (!section) {
      return;
    }
    var wide = window.matchMedia('(min-width: 64em) and (min-height: 43em)');
    var stations = all('.station', section);
    var steps = all('.walk-step', section);
    var last = stations.length - 1;
    var on = false;
    var current = -1;

    function room() {
      return section.offsetHeight - window.innerHeight;
    }

    function update() {
      if (!on) {
        return;
      }
      var space = room();
      var raw = space > 0 ? clamp(-section.getBoundingClientRect().top / space, 0, 1) * last : 0;
      var index = clamp(Math.floor(raw + 0.5), 0, last);
      section.style.setProperty('--p', String(index));
      section.style.setProperty('--lean', ((raw - index) * 0.3).toFixed(4));
      section.style.setProperty('--along', raw.toFixed(4));
      if (index !== current) {
        current = index;
        stations.forEach(function (station, n) {
          station.classList.toggle('is-current', n === index);
        });
        steps.forEach(function (step, n) {
          step.classList.toggle('is-current', n === index);
          step.classList.toggle('is-done', n < index);
        });
      }
    }

    function set() {
      on = animate && wide.matches;
      root.classList.toggle('walk-on', on);
      current = -1;
      if (on) {
        update();
      } else {
        section.style.removeProperty('--p');
        section.style.removeProperty('--lean');
        section.style.removeProperty('--along');
        stations.concat(steps).forEach(function (element) {
          element.classList.remove('is-current', 'is-done');
        });
      }
    }

    // Focus that lands in a station brings that station to the camera.
    stations.forEach(function (station, index) {
      station.addEventListener('focusin', function () {
        if (on && index !== current) {
          window.scrollTo(0, window.scrollY + section.getBoundingClientRect().top + room() * (index / last));
        }
      });
    });
    wide.addEventListener('change', set);
    onScroll(update);
    set();
  }

  /* Tabs. Without this file every panel is shown, each under its title. */
  function tabs() {
    all('.tabs').forEach(function (list) {
      var items = all('.tab', list);

      function select(tab, focus) {
        items.forEach(function (item) {
          var chosen = item === tab;
          item.setAttribute('aria-selected', String(chosen));
          item.tabIndex = chosen ? 0 : -1;
          document.getElementById(item.getAttribute('aria-controls')).classList.toggle('is-active', chosen);
        });
        list.setAttribute('data-active', String(items.indexOf(tab)));
        if (focus) {
          tab.focus();
        }
      }

      items.forEach(function (tab, index) {
        tab.addEventListener('click', function () {
          select(tab, false);
        });
        tab.addEventListener('keydown', function (event) {
          var to = null;
          if (event.key === 'ArrowRight') {
            to = items[(index + 1) % items.length];
          } else if (event.key === 'ArrowLeft') {
            to = items[(index + items.length - 1) % items.length];
          } else if (event.key === 'Home') {
            to = items[0];
          } else if (event.key === 'End') {
            to = items[items.length - 1];
          }
          if (to) {
            event.preventDefault();
            select(to, true);
          }
        });
      });

      // Start on the visitor's own system.
      if (list.hasAttribute('data-os') && !/win/i.test(navigator.platform || navigator.userAgent || '')) {
        select(items[1], false);
      }
    });
  }

  function write(text, source) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      return navigator.clipboard.writeText(text);
    }
    // No clipboard API, as on a page opened from a file in some browsers.
    return new Promise(function (resolve, reject) {
      var range = document.createRange();
      var selection = window.getSelection();
      range.selectNodeContents(source);
      selection.removeAllRanges();
      selection.addRange(range);
      if (document.execCommand('copy')) {
        selection.removeAllRanges();
        resolve();
      } else {
        reject(new Error('copy refused'));
      }
    });
  }

  function copying() {
    var status = one('.copy-status');
    all('.copy').forEach(function (button) {
      var code = one('code', button.closest('.code'));
      var timer = 0;
      button.addEventListener('click', function () {
        write(code.textContent, code).then(
          function () {
            button.classList.add('is-done');
            if (status) {
              status.textContent = one('.copy-done', button).textContent;
            }
            window.clearTimeout(timer);
            timer = window.setTimeout(function () {
              button.classList.remove('is-done');
              if (status) {
                status.textContent = '';
              }
            }, 1600);
          },
          function () {
            // The browser refused: leave the text selected for Ctrl+C.
            var range = document.createRange();
            range.selectNodeContents(code);
            window.getSelection().removeAllRanges();
            window.getSelection().addRange(range);
          }
        );
      });
    });
  }

  // Numbers count up to the value the page has. The value itself stays in the
  // document for assistive technology while the visible copy moves. A number
  // that is a name, such as a port, is marked `data-fixed` and stands still.
  function counts() {
    var numbers = all('.stat-number:not([data-fixed])').filter(function (element) {
      return /^\d+$/.test(element.textContent.trim());
    });
    numbers.forEach(function (element) {
      var written = element.textContent.trim();
      var shown = decoration('count');
      var kept = make('span', 'sr');
      shown.textContent = '0';
      kept.textContent = written;
      element.textContent = '';
      element.appendChild(shown);
      element.appendChild(kept);
    });
    whenSeen(numbers, function (element) {
      var shown = one('.count', element);
      var target = Number(one('.sr', element).textContent);
      var start = 0;

      function step(now) {
        if (!start) {
          start = now;
        }
        var part = clamp((now - start - 150) / 1200, 0, 1);
        shown.textContent = String(Math.round(target * (1 - Math.pow(2, -10 * part)) / (1 - Math.pow(2, -10))));
        if (part < 1) {
          window.requestAnimationFrame(step);
        }
      }
      window.requestAnimationFrame(step);
    });
  }

  /* Notes on a block of code. Pointing at a note lights the lines it is
     about, and on a wide window each note stands next to its lines. */
  function annotations() {
    var wide = window.matchMedia('(min-width: 64em)');
    var boxes = all('.annot').map(function (box) {
      var notes = all('.note-item', box);

      function light(number) {
        if (number) {
          box.setAttribute('data-on', number);
        } else {
          box.removeAttribute('data-on');
        }
        notes.forEach(function (note) {
          note.classList.toggle('is-on', note.getAttribute('data-note') === number);
        });
      }

      notes.forEach(function (note) {
        var number = note.getAttribute('data-note');
        note.addEventListener('pointerenter', function () {
          light(number);
        });
        note.addEventListener('pointerleave', function (event) {
          if (event.pointerType === 'mouse') {
            light('');
          }
        });
      });
      return { box: box, notes: notes, list: one('.notes', box) };
    });

    // Where an element starts inside the box, as the layout has it: a window
    // that is still coming in is moved and turned, and its lines with it.
    function topIn(element, box) {
      var top = 0;
      while (element && element !== box) {
        top += element.offsetTop;
        element = element.offsetParent;
      }
      return top;
    }

    function place() {
      boxes.forEach(function (item) {
        var on = wide.matches;
        var tops = [];
        var heights = [];
        item.box.classList.remove('is-placed');
        item.notes.forEach(function (note) {
          note.style.removeProperty('top');
        });
        item.list.style.removeProperty('min-height');
        if (!on) {
          return;
        }
        var base = topIn(item.list, item.box);
        item.notes.forEach(function (note) {
          var line = one('.m' + note.getAttribute('data-note'), item.box);
          tops.push(line ? topIn(line, item.box) - base : 0);
          heights.push(note.offsetHeight);
        });
        var floor = 0;
        item.box.classList.add('is-placed');
        item.notes.forEach(function (note, index) {
          var top = Math.max(tops[index] - 14, floor);
          note.style.top = top.toFixed(0) + 'px';
          floor = top + heights[index] + 12;
        });
        item.list.style.minHeight = floor.toFixed(0) + 'px';
      });
    }

    if (boxes.length) {
      place();
      window.addEventListener('resize', later(place, 200));
      if (document.fonts && document.fonts.ready) {
        document.fonts.ready.then(place);
      }
    }
  }

  /* If anything in the setup throws, nothing may stay hidden: the classes
     that hide are taken away and the page stands as it is written. The error
     still reaches the console. */
  function rescue() {
    root.classList.remove('js', 'motion', 'live', 'demo-on', 'intro-on', 'menu-open', 'walk-on');
    all('main, footer').forEach(function (element) {
      element.inert = false;
    });
  }

  try {
    root.classList.add('js', 'live');
    navigation();
    tabs();
    copying();
    annotations();
    if (animate) {
      reveals();
      counts();
      parallax();
      progress();
      if (fine && !matches('(forced-colors: active)')) {
        tilt();
      }
    }
    walk();
    window.addEventListener('scroll', request, { passive: true });
    window.addEventListener('resize', request);
    request();
  } catch (error) {
    rescue();
    throw error;
  }
})();
