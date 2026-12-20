/* Briven site: what every page shares. No library is needed here.

   Everything a visitor can read is written in the pages. This file works
   the menu, the tabs, the copy buttons, the list of a long page and the box
   that pauses motion; it brings sections in, leans cards toward the pointer
   and moves layers. Motion changes only transform and opacity (see
   DESIGN.md). With reduced motion, or when this file starts late, nothing
   is hidden or animated and the controls still work. */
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
  // boot.js takes `motion` away when this file starts late: the page has
  // been shown as it is written, and nothing may hide it again.
  var animate = !reduce && root.classList.contains('motion');
  var fine = matches('(hover: hover) and (pointer: fine)');

  /* One frame per scroll or resize, shared by all that follows the scroll
     position. Each watcher reads first and writes after. */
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
    var words = all('.menu-label', toggle);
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
      // The button is named by the word it shows.
      words[0].setAttribute('aria-hidden', String(open));
      words[1].setAttribute('aria-hidden', String(!open));
      root.classList.toggle('menu-open', open);
      rest.forEach(function (element) {
        element.inert = open;
      });
      if (open) {
        header.classList.remove('is-closing');
        header.classList.add('is-open');
        // The sheet covers the page, and its links stand before the button:
        // the first of them is next for the keyboard.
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
    // What takes focus is shown at once: the Tab key can reach a control
    // whose block has not come in yet.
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

  /* Tabs. Without this file every panel is shown under its title. The tabs
     for the two systems move together, and the choice is kept for the visit. */
  function tabs() {
    var lists = all('.tabs').map(function (list) {
      return { list: list, items: all('.tab', list), os: list.hasAttribute('data-os') };
    });

    function show(set, index, focus) {
      set.items.forEach(function (item, n) {
        var chosen = n === index;
        item.setAttribute('aria-selected', String(chosen));
        item.tabIndex = chosen ? 0 : -1;
        document.getElementById(item.getAttribute('aria-controls')).classList.toggle('is-active', chosen);
      });
      if (focus) {
        set.items[index].focus();
      }
    }

    function select(set, index, focus) {
      lists.forEach(function (other) {
        if (other === set || (set.os && other.os)) {
          show(other, index, focus && other === set);
        }
      });
      if (set.os) {
        try {
          window.sessionStorage.setItem('briven:os', index ? '1' : '0');
        } catch (error) {
          // Storage is blocked: the choice holds for this page.
        }
      }
    }

    lists.forEach(function (set) {
      var count = set.items.length;
      set.items.forEach(function (tab, index) {
        tab.addEventListener('click', function () {
          select(set, index, false);
        });
        tab.addEventListener('keydown', function (event) {
          var to = { ArrowRight: (index + 1) % count, ArrowLeft: (index + count - 1) % count, Home: 0, End: count - 1 }[event.key];
          if (to !== undefined) {
            event.preventDefault();
            select(set, to, true);
          }
        });
      });
    });

    // Start on what the visitor chose before, or on their own system.
    var kept = null;
    try {
      kept = window.sessionStorage.getItem('briven:os');
    } catch (error) {
      kept = null;
    }
    var first = kept === '0' || kept === '1' ? Number(kept) : /win/i.test(navigator.platform || navigator.userAgent || '') ? 0 : 1;
    lists.forEach(function (set) {
      if (set.os && first) {
        show(set, first, false);
      }
    });
  }

  // No clipboard, as on a page not served securely: a refusal like others.
  function write(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      return navigator.clipboard.writeText(text);
    }
    return Promise.reject(new Error('no clipboard'));
  }

  /* A button copies the block it names, or the code of its window. The mark
     of a section stands in no window and copies its own address. */
  function copying() {
    var status = one('.copy-status');
    var clearing = 0;

    // One line for every button, which empties itself.
    function say(words, wait) {
      status.textContent = words;
      window.clearTimeout(clearing);
      clearing = window.setTimeout(function () {
        status.textContent = '';
      }, wait);
    }

    all('.copy, .anchor').forEach(function (button) {
      var from = button.getAttribute('data-from');
      var block = button.closest('.code');
      var code = from ? document.getElementById(from) : block ? one('code', block) : null;
      var timer = 0;
      button.addEventListener('click', function () {
        write(code ? code.textContent : button.href).then(
          function () {
            button.classList.add('is-done');
            say(button.getAttribute('data-done') || one('.copy-done', button).textContent, 1600);
            window.clearTimeout(timer);
            timer = window.setTimeout(function () {
              button.classList.remove('is-done');
            }, 1600);
          },
          function () {
            // Refused. A block is left selected for the keyboard, in a
            // file once it has opened and got its colors.
            var file = code && code.closest('details');
            var pick = function () {
              var range = document.createRange();
              var chosen = window.getSelection();
              range.selectNodeContents(code);
              chosen.removeAllRanges();
              chosen.addRange(range);
            };
            if (file && !file.open) {
              file.addEventListener('toggle', pick, { once: true });
              file.open = true;
            } else if (code) {
              pick();
            }
            say(status.getAttribute(code ? 'data-failed' : 'data-failed-link'), 6000);
          }
        );
      });
    });
  }

  /* The list of a long page marks the section being read, and the list
     that opens closes when one of its links is taken. */
  function contents() {
    var links = all('.toc a, .toc-drop a');
    var drop = one('.toc-drop');
    var now = one('.toc-now');
    var sections = all('.doc-main > section');
    var current = null;
    if (!drop || !sections.length) {
      return;
    }
    // The section being read is the last that began above a line: three
    // tenths down the window, or in a low one just under where a link
    // lands a section.
    onScroll(function (y, height) {
      var line = Math.max(height * 0.3, (parseFloat(window.getComputedStyle(root).scrollPaddingTop) || 0) + 24);
      var reading = null;
      sections.forEach(function (section) {
        if (section.getBoundingClientRect().top <= line) {
          reading = section;
        }
      });
      if (reading && reading.getBoundingClientRect().bottom <= line) {
        reading = null;
      }
      var id = reading ? reading.id : '';
      var name = '';
      if (id === current) {
        return;
      }
      current = id;
      links.forEach(function (link) {
        if (id && link.hash === '#' + id) {
          link.setAttribute('aria-current', 'location');
          name = link.lastChild.textContent.trim();
        } else {
          link.removeAttribute('aria-current');
        }
      });
      now.textContent = name;
    });
    all('a', drop).forEach(function (link) {
      link.addEventListener('click', function () {
        var target = document.getElementById(link.hash.slice(1));
        drop.open = false;
        // The list closes around the focused link: the section takes the
        // focus, and the keyboard goes on from there.
        if (target) {
          target.tabIndex = -1;
          target.focus({ preventScroll: true });
        }
      });
    });
    drop.addEventListener('keydown', function (event) {
      if (event.key === 'Escape' && drop.open) {
        drop.open = false;
        // The bar is in view already, so the page stays.
        one('summary', drop).focus({ preventScroll: true });
      }
    });
  }

  /* The box in the footer stops what moves by itself: the stylesheet reads
     the class, home.js and scene.js hear the event, and the choice is kept
     for the visit. */
  function pausing() {
    var box = one('.pause-box');
    var kept = null;
    if (!box) {
      return;
    }
    try {
      kept = window.sessionStorage.getItem('briven:still');
    } catch (error) {
      kept = null;
    }

    function set(on) {
      box.checked = on;
      root.classList.toggle('still', on);
      document.dispatchEvent(new CustomEvent('briven:still'));
    }

    // Only the two digits count. With no note, a box that the browser
    // restored stays as it is.
    set(kept === '1' || (kept !== '0' && box.checked));
    box.addEventListener('change', function () {
      set(box.checked);
      try {
        window.sessionStorage.setItem('briven:still', box.checked ? '1' : '0');
      } catch (error) {
        // Storage is blocked: the choice holds for this page.
      }
    });
  }

  /* A file shown whole is plain text. When first opened, its JSON gets the
     colors of the other blocks; the text stays, so a copy is still the file. */
  function files() {
    all('.file').forEach(function (file) {
      file.addEventListener('toggle', function () {
        var code = one('code', file);
        if (!file.open || code.firstElementChild) {
          return;
        }
        var text = code.textContent;
        var token = /("(?:[^"\\]|\\.)*")(?=(\s*:)?)|(-?\d[\d.eE+-]*)|true|false|null/g;
        var last = 0;
        var found = token.exec(text);
        code.textContent = '';
        code.classList.add('j');
        while (found) {
          var part = make('span', found[1] ? (found[2] ? 'k' : 's') : found[3] ? 'n' : 'b');
          part.textContent = found[0];
          code.appendChild(document.createTextNode(text.slice(last, found.index)));
          code.appendChild(part);
          last = token.lastIndex;
          found = token.exec(text);
        }
        code.appendChild(document.createTextNode(text.slice(last)));
      });
    });
  }

  // Numbers count up to the page's value, which stays in the document for
  // assistive technology. A name, such as a port, is `data-fixed`.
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
    whenSeen(
      numbers,
      function (element) {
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
      },
      '0px'
    );
  }

  /* Notes on a block of code. Pointing at a note lights its lines, and on
     a wide window each note stands next to them. */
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

    // Where an element starts inside the box as the layout has it: a window
    // that is still coming in is moved and turned.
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

  /* If the setup throws, nothing may stay hidden: the classes that hide
     go. The error still reaches the console. */
  function rescue() {
    root.classList.remove('js', 'motion', 'live', 'demo-on', 'intro-on', 'menu-open');
    all('main, footer').forEach(function (element) {
      element.inert = false;
    });
  }

  try {
    root.classList.add('js', 'live');
    navigation();
    tabs();
    copying();
    contents();
    pausing();
    files();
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
    window.addEventListener('scroll', request, { passive: true });
    window.addEventListener('resize', request);
    request();
  } catch (error) {
    rescue();
    throw error;
  }
})();
