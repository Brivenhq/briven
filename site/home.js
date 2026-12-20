/* Briven site, home page only: the demo, the ticker and smooth scrolling.
   It needs GSAP, ScrollTrigger and Lenis from /vendor/.

   It holds no command, no output and no number of its own: the terminal
   types what the page has, and the amount rolls between the page's two
   values. A change of mode is said with a `briven:mode` event, which
   scene.js hears. If a library is missing or the setup throws, `demo-on` is
   taken away and the page shows both runs as they are written. */
(function () {
  'use strict';

  var root = document.documentElement;
  var gsap = window.gsap;
  var ScrollTrigger = window.ScrollTrigger;
  if (!gsap || !ScrollTrigger) {
    root.classList.remove('demo-on');
    return;
  }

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

  function later(fn, wait) {
    var timer = 0;
    return function () {
      window.clearTimeout(timer);
      timer = window.setTimeout(fn, wait);
    };
  }

  var animate = !window.matchMedia('(prefers-reduced-motion: reduce)').matches && root.classList.contains('motion');
  var PINNED = '(min-width: 64em) and (min-height: 43em) and (hover: hover) and (pointer: fine)';
  var lenis = null;

  function whenSeen(trigger, fn, start) {
    ScrollTrigger.create({ trigger: trigger, start: start || 'top 86%', once: true, onEnter: fn });
  }

  // Smooth scrolling eases wheel input. Touch and keyboard stay native.
  function smooth() {
    if (!window.Lenis) {
      return;
    }
    lenis = new window.Lenis({ lerp: 0.11, anchors: true });
    lenis.on('scroll', ScrollTrigger.update);
    gsap.ticker.add(function (time) {
      lenis.raf(time * 1000);
    });
    gsap.ticker.lagSmoothing(0);
    document.addEventListener('briven:menu', function (event) {
      if (event.detail.open) {
        lenis.stop();
      } else {
        lenis.start();
      }
    });
  }

  /* The demo. The page has both runs and both amounts; this shows one at a
     time. `level` only goes up: requests out (1), then responses in (2). */
  function demo() {
    var stage = one('.stage');
    var toggle = one('.switch', stage);
    var status = one('.mode-status', stage);
    var exit = one('.exit', stage);
    var command = one('.cmd', stage);
    var healthy = one('.response[data-state="healthy"] .amount', stage);
    var regressed = one('.response[data-state="regressed"] .amount', stage);
    var cards = all('.response', stage).filter(function (card) {
      return card.getAttribute('data-state') !== 'regressed';
    });
    var requests = cards.map(function (card) {
      return one('.request', card);
    });
    var badges = cards.map(function (card) {
      return one('.badge', card);
    });
    var bodies = cards.map(function (card) {
      return one('.json', card);
    });
    var runs = {};
    var lines = {};
    var amounts = { healthy: healthy.textContent, regressed: regressed.textContent };
    var said = make('span', 'sr');
    var characters = [];
    var mode = 'healthy';
    var level = animate ? 0 : 2;
    var printing = null;

    all('.run', stage).forEach(function (run) {
      runs[run.getAttribute('data-state')] = run;
    });

    // The amount: two stacked copies, plain and red, whose last digit rolls.
    (function () {
      var from = amounts.healthy;
      var to = amounts.regressed;
      var same = from.length - 1;
      if (from.length !== to.length || from.slice(0, same) !== to.slice(0, same)) {
        return;
      }
      var roll = decoration('roll');
      ['roll-layer', 'roll-layer roll-bad'].forEach(function (name) {
        var layer = make('span', name);
        var view = make('span', 'roll-window');
        var column = make('span', 'roll-col');
        [from.charAt(same), to.charAt(same)].forEach(function (digit) {
          var cell = make('span');
          cell.textContent = digit;
          column.appendChild(cell);
        });
        view.appendChild(column);
        layer.appendChild(document.createTextNode(from.slice(0, same)));
        layer.appendChild(view);
        roll.appendChild(layer);
      });
      roll.appendChild(make('span', 'roll-glow'));
      said.textContent = from;
      healthy.textContent = '';
      healthy.appendChild(roll);
      healthy.appendChild(said);
    })();

    if (animate) {
      // The command, one box per character, and each run, one box per line.
      var typed = command.textContent;
      command.textContent = '';
      typed.split('').forEach(function (character) {
        var cell = make('span', 'ch');
        cell.textContent = character;
        command.appendChild(cell);
        characters.push(cell);
      });
      Object.keys(runs).forEach(function (key) {
        var code = one('code', runs[key]);
        var line = make('span', 'tl');
        var found = [line];
        Array.prototype.slice.call(code.childNodes).forEach(function (node) {
          if (node.nodeType !== 3) {
            line.appendChild(node);
            return;
          }
          node.nodeValue.split('\n').forEach(function (part, index) {
            if (index > 0) {
              line = make('span', 'tl');
              found.push(line);
            }
            if (part) {
              line.appendChild(document.createTextNode(part));
            }
          });
        });
        code.textContent = '';
        found.forEach(function (each) {
          code.appendChild(each);
        });
        lines[key] = found;
      });
      gsap.set(characters, { opacity: 0 });
      gsap.set(lines.healthy.concat(lines.regressed), { opacity: 0 });
      gsap.set(requests, { opacity: 0, x: -10 });
      gsap.set(badges, { opacity: 0, scale: 0.7 });
      gsap.set(bodies, { opacity: 0, y: 14 });
      command.classList.add('is-idle');
    }

    function describe() {
      status.textContent = one('figcaption', runs[mode]).textContent;
    }

    function result() {
      exit.textContent = one('.exit-code', runs[mode]).textContent;
    }

    // Types the command, then prints the run of the current mode.
    function print(fast) {
      describe();
      if (!animate) {
        result();
        return;
      }
      if (printing) {
        printing.kill();
      }
      var each = fast ? 0.011 : 0.026;
      var start = fast ? 0.1 : 0.3;
      var output = lines[mode];
      exit.textContent = '';
      gsap.set(characters, { opacity: 0 });
      gsap.set(lines.healthy.concat(lines.regressed), { opacity: 0 });
      characters.forEach(function (cell) {
        cell.classList.remove('is-caret');
      });
      command.classList.add('is-idle');
      printing = gsap.timeline();
      characters.forEach(function (cell, index) {
        printing.call(
          function () {
            command.classList.remove('is-idle');
            if (index > 0) {
              characters[index - 1].classList.remove('is-caret');
            }
            cell.classList.add('is-caret');
            gsap.set(cell, { opacity: 1 });
          },
          null,
          start + index * each
        );
      });
      var done = start + characters.length * each + 0.28;
      printing.call(
        function () {
          characters[characters.length - 1].classList.remove('is-caret');
        },
        null,
        done
      );
      output.forEach(function (line, index) {
        printing.set(line, { opacity: 1 }, done + index * 0.09);
      });
      printing.call(result, null, done + output.length * 0.09);
    }

    function send() {
      if (level >= 1) {
        return;
      }
      level = 1;
      gsap.to(requests, { opacity: 1, x: 0, duration: 0.7, stagger: 0.22, clearProps: 'transform' });
    }

    function respond(now) {
      if (level >= 2) {
        return;
      }
      send();
      level = 2;
      gsap.to(badges, { opacity: 1, scale: 1, duration: now ? 0 : 0.5, ease: 'back.out(2.4)', delay: now ? 0 : 0.25, stagger: now ? 0 : 0.22 });
      gsap.to(bodies, { opacity: 1, y: 0, duration: now ? 0 : 0.8, delay: now ? 0 : 0.3, stagger: now ? 0 : 0.22, clearProps: 'transform' });
    }

    function setMode(next, fast) {
      if (next === mode) {
        return;
      }
      mode = next;
      stage.setAttribute('data-mode', mode);
      root.setAttribute('data-mode', mode);
      toggle.setAttribute('aria-checked', String(mode === 'regressed'));
      said.textContent = amounts[mode];
      if (!said.parentNode) {
        healthy.textContent = amounts[mode];
        healthy.classList.toggle('bad', mode === 'regressed');
      }
      if (level < 2) {
        respond(true);
      }
      print(fast);
      document.dispatchEvent(new CustomEvent('briven:mode', { detail: { mode: mode } }));
    }

    toggle.addEventListener('click', function () {
      setMode(mode === 'regressed' ? 'healthy' : 'regressed', true);
    });
    all('.mode-side', stage).forEach(function (side) {
      side.addEventListener('click', function () {
        setMode(side.getAttribute('data-side'), true);
      });
    });

    describe();
    if (!animate) {
      result();
      return;
    }

    // The command is typed as the requests go out, and the answers follow
    // by themselves: nothing stands empty while the stage comes in.
    whenSeen(
      stage,
      function () {
        send();
        print(false);
        gsap.delayedCall(0.8, respond);
      },
      'top 72%'
    );

    // Wide screens with a mouse: the stage is pinned and the story follows
    // the scroll.
    gsap.matchMedia().add(PINNED, function () {
      var beats = all('.beat', stage);
      var rails = beats.map(function (beat) {
        var rail = decoration('beat-rail');
        beat.appendChild(rail);
        return rail;
      });
      var cuts = [0, 0.24, 0.52, 1];
      var current = -1;
      stage.classList.add('is-pinned');

      function setBeat(index) {
        if (index === current) {
          return;
        }
        var before = current;
        current = index;
        beats.forEach(function (beat, at) {
          beat.classList.toggle('is-current', at === index);
        });
        if (index >= 1) {
          respond(false);
        }
        if (index === 2) {
          setMode('regressed', true);
        } else if (before === 2) {
          setMode('healthy', true);
        }
      }

      setBeat(0);
      ScrollTrigger.create({
        trigger: stage,
        start: 'center center',
        end: '+=170%',
        pin: true,
        anticipatePin: 1,
        refreshPriority: 1,
        onUpdate: function (self) {
          var at = self.progress;
          setBeat(at < cuts[1] ? 0 : at < cuts[2] ? 1 : 2);
          rails.forEach(function (rail, index) {
            var local = (at - cuts[index]) / (cuts[index + 1] - cuts[index]);
            gsap.set(rail, { scaleY: Math.max(0, Math.min(1, local)) });
          });
        },
      });

      return function () {
        stage.classList.remove('is-pinned');
        beats.forEach(function (beat) {
          beat.classList.remove('is-current');
        });
        rails.forEach(function (rail) {
          rail.remove();
        });
        respond(false);
      };
    });
  }

  /* The ticker. The page has the words once; copies fill the row. Scrolling
     speeds it up and sets its direction. */
  function marquee() {
    var box = one('.marquee');
    if (!box) {
      return;
    }
    var track = one('.marquee-track', box);
    var words = Array.prototype.slice.call(track.children);
    var set = gsap.quickSetter(track, 'x', 'px');
    var width = 0;
    var x = 0;
    var direction = -1;
    var boost = 1;
    var wanted = 1;
    var inView = false;
    var still = root.classList.contains('still');

    function fill() {
      all('[aria-hidden="true"]', track).forEach(function (copy) {
        track.removeChild(copy);
      });
      width = track.scrollWidth;
      if (!width) {
        return;
      }
      var copies = Math.ceil((window.innerWidth * 1.5) / width) + 1;
      for (var n = 0; n < copies; n++) {
        words.forEach(function (word) {
          var copy = word.cloneNode(true);
          copy.setAttribute('aria-hidden', 'true');
          track.appendChild(copy);
        });
      }
    }

    fill();
    window.addEventListener('resize', later(fill, 200));
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(fill);
    }
    ScrollTrigger.create({
      trigger: box,
      start: 'top bottom',
      end: 'bottom top',
      onToggle: function (self) {
        inView = self.isActive;
      },
    });
    ScrollTrigger.create({
      start: 0,
      end: 'max',
      onUpdate: function (self) {
        var velocity = self.getVelocity();
        if (Math.abs(velocity) > 30) {
          direction = velocity > 0 ? -1 : 1;
        }
        wanted = 1 + Math.min(4, Math.abs(velocity) / 400);
      },
    });
    // The box in the footer stops it.
    document.addEventListener('briven:still', function () {
      still = root.classList.contains('still');
    });
    gsap.ticker.add(function (time, delta) {
      if (!inView || !width || still) {
        return;
      }
      boost += (wanted - boost) * 0.1;
      wanted += (1 - wanted) * 0.08;
      x += direction * 70 * boost * (delta / 1000);
      if (x <= -width) {
        x += width;
      } else if (x > 0) {
        x -= width;
      }
      set(x);
    });
  }

  /* Three small diagrams, one per column, each played once. */
  function diagrams() {
    var list = one('.columns');
    if (!list) {
      return;
    }
    var timelines = all('.column', list).map(function (column, index) {
      var wire = one('.d-wire', column);
      var dot = one('.d-dot', column);
      var chip = one('.d-ok, .d-bad', column);
      var timeline = gsap.timeline({ paused: true });
      if (index === 0) {
        timeline
          .from(wire, { scaleX: 0, transformOrigin: 'left center', duration: 0.8, ease: 'expo.inOut' }, 0.1)
          .from(dot, { opacity: 0, duration: 0.2 }, 0.3)
          .to(dot, { x: 200, duration: 1, ease: 'expo.inOut' }, 0.45)
          .from(chip, { opacity: 0, scale: 0.6, transformOrigin: 'center', duration: 0.5, ease: 'back.out(2.4)' }, 1.25);
      } else if (index === 1) {
        timeline
          .from(one('.d-doc', column), { opacity: 0, y: 8, duration: 0.7 }, 0.1)
          .from(one('.d-frame', column), { opacity: 0, scale: 1.25, transformOrigin: 'center', duration: 0.9, ease: 'expo.inOut' }, 0.4)
          .from(chip, { opacity: 0, scale: 0.6, transformOrigin: 'center', duration: 0.5, ease: 'back.out(2.4)' }, 1.15);
      } else {
        var nodes = all('.d-node', column);
        timeline
          .from(nodes[0], { opacity: 0, x: -8, duration: 0.6 }, 0.1)
          .from(wire, { scaleX: 0, transformOrigin: 'left center', duration: 0.7, ease: 'expo.inOut' }, 0.3)
          .from(dot, { opacity: 0, duration: 0.2 }, 0.4)
          .to(dot, { x: 68, duration: 0.8, ease: 'expo.inOut' }, 0.5)
          .from(nodes[1], { opacity: 0, x: 8, duration: 0.6 }, 1.0)
          .to(dot, { opacity: 0, duration: 0.2 }, 1.2)
          .from(chip, { opacity: 0, scale: 0.6, transformOrigin: 'center', duration: 0.5, ease: 'back.out(2.4)' }, 1.3);
      }
      return timeline;
    });
    whenSeen(
      list,
      function () {
        timelines.forEach(function (timeline, index) {
          gsap.delayedCall(0.2 + index * 0.16, function () {
            timeline.play();
          });
        });
      },
      'top 80%'
    );
  }

  // The four checks tick in one by one.
  function ticks() {
    var list = one('.ticks');
    if (!list) {
      return;
    }
    var rows = all('.tick', list).map(function (row) {
      var parts = { mark: one('.tick-mark', row), icon: one('.tick-mark .icon', row), text: one('.tick-text', row) };
      gsap.set(parts.mark, { scale: 0 });
      gsap.set(parts.icon, { opacity: 0, x: -6 });
      gsap.set(parts.text, { opacity: 0, y: 18 });
      return parts;
    });
    whenSeen(
      list,
      function () {
        rows.forEach(function (parts, index) {
          var at = index * 0.14;
          gsap.to(parts.text, { opacity: 1, y: 0, delay: at, clearProps: 'transform,opacity' });
          gsap.to(parts.mark, { scale: 1, duration: 0.5, ease: 'back.out(2.4)', delay: at + 0.1 });
          gsap.to(parts.icon, { opacity: 1, x: 0, duration: 0.4, delay: at + 0.28 });
        });
      },
      'top 82%'
    );
  }

  // The scroll cue leaves as soon as the page has moved.
  function cue() {
    var element = one('.scroll-cue');
    if (element) {
      // At nothing GSAP also hides it, from the keyboard as from the eye.
      gsap.to(element, { autoAlpha: 0, ease: 'none', scrollTrigger: { start: 0, end: 240, scrub: true } });
    }
  }

  /* If the setup throws, nothing may stay hidden: the class that folds the
     demo is taken away, every animation is stopped and what GSAP wrote on
     elements is cleared. The error still reaches the console. */
  function rescue() {
    root.classList.remove('demo-on', 'staged');
    ScrollTrigger.getAll().forEach(function (trigger) {
      trigger.kill(true);
    });
    gsap.globalTimeline.clear();
    gsap.set(all('main *'), { clearProps: 'all' });
    if (lenis) {
      lenis.destroy();
    }
  }

  try {
    root.classList.add('demo-on', 'staged');
    gsap.registerPlugin(ScrollTrigger);
    gsap.defaults({ ease: 'expo.out', duration: 0.9 });
    ScrollTrigger.config({ ignoreMobileResize: true });
    if (animate) {
      smooth();
    }
    demo();
    if (animate) {
      diagrams();
      ticks();
      marquee();
      cue();
    }
    ScrollTrigger.sort();
    ScrollTrigger.refresh();
  } catch (error) {
    rescue();
    throw error;
  }

  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(function () {
      ScrollTrigger.refresh();
    });
  }
})();
