/* Briven site, home page only: the signal field behind the hero and the
   demo. WebGL 1, written by hand, with no library.

   The field is a sheet of strands in perspective: each strand is one response
   on its way back, and the green packets on it are its "200 OK". While the
   demo's mock is healthy the strands flow together. When home.js says that
   the mode is "regressed", about one strand in six turns red and breaks into
   steps, and its packets stay green: the status still says that all is well.

   This file runs twice. The page runs it as a script, which reads the layout,
   the pointer and the demo's mode. It then starts the same file as a worker
   and hands it the canvas. Asking a browser for a WebGL context can hold a
   thread for a long time, and in the worker that thread is not the page's:
   the page stays free to scroll and to answer. A browser that cannot draw
   from a worker draws in the page instead.

   The page has a drawn still of the same field under the canvas. It stays if
   WebGL is missing or slow, if this file fails, and until the first frame is
   on the canvas. With reduced motion the canvas shows single frames: one at
   the start, and one whenever the mode or the size of the window changes.

   Colors are read from the stylesheet's palette, so none is written here. */
(function () {
  'use strict';

  var START = 14;

  var STRAND_VERTEX = [
    'attribute vec2 aPos;',
    'attribute vec4 aSeed;',
    'uniform mat4 uView;',
    'uniform vec2 uSize;',
    'uniform float uTime;',
    'uniform float uBad;',
    'uniform float uShock;',
    'uniform float uWidth;',
    'uniform float uFade;',
    'uniform vec3 uColA;',
    'uniform vec3 uColB;',
    'uniform vec3 uColC;',
    'uniform vec3 uColBad;',
    'varying float vSide;',
    'varying vec3 vColor;',
    'varying float vAlpha;',
    'varying float vPulse;',
    'float wave(vec2 p, float t) {',
    '  return 0.36 * sin(p.x * 0.55 + p.y * 0.5 + t * 0.42)',
    '    + 0.2 * sin(p.x * 1.15 - p.y * 0.85 - t * 0.33 + 1.7)',
    '    + 0.1 * sin(p.x * 2.3 + p.y * 1.9 + t * 0.6 + 0.4);',
    '}',
    'vec3 curve(float t, float broken) {',
    '  float x = mix(-9.5, 9.5, t);',
    '  float z = mix(2.6, -10.0, pow(aSeed.x, 1.15));',
    '  float lane = z + aSeed.w * 0.6;',
    '  float flowing = wave(vec2(x, lane), uTime);',
    '  float cell = floor(x * 1.4 + aSeed.z * 7.0);',
    '  float noise = fract(sin(cell * 12.9898 + floor(uTime * 2.5) * 78.233 + aSeed.w * 37.0) * 43758.5453) - 0.5;',
    '  float stepped = wave(vec2((cell - aSeed.z * 7.0) / 1.4, lane), uTime) + noise * 0.34;',
    '  float y = mix(flowing, stepped, broken) + (aSeed.z - 0.5) * 0.07;',
    '  y += uShock * 0.07 * sin(x * 7.0 + uTime * 26.0 + aSeed.w * 40.0);',
    '  return vec3(x, y, z);',
    '}',
    'void main() {',
    '  float broken = step(0.83, aSeed.y) * uBad;',
    '  vec3 p = curve(aPos.x, broken);',
    '  vec3 q = curve(aPos.x + 0.003, broken);',
    '  vec4 a = uView * vec4(p, 1.0);',
    '  vec4 b = uView * vec4(q, 1.0);',
    '  vec2 sa = a.xy / a.w * uSize;',
    '  vec2 sb = b.xy / b.w * uSize;',
    '  vec2 dir = sb - sa;',
    '  float len = length(dir);',
    '  dir = len > 0.0001 ? dir / len : vec2(1.0, 0.0);',
    '  float width = uWidth * clamp(7.0 / max(a.w, 0.6), 0.55, 1.9);',
    '  float ph = fract(aPos.x * (1.0 + aSeed.w) - uTime * (0.035 + aSeed.z * 0.05) + aSeed.y * 9.0);',
    '  float pulse = smoothstep(0.0, 0.045, ph) * (1.0 - smoothstep(0.045, 0.052, ph)) * step(aSeed.w, 0.55);',
    '  width *= 1.0 + pulse * 0.9;',
    '  vec2 off = vec2(-dir.y, dir.x) * aPos.y * width;',
    '  gl_Position = vec4((sa + off) / uSize * a.w, a.z, a.w);',
    '  float depth = aSeed.x;',
    '  vec3 col = mix(uColA, uColB, smoothstep(0.15, 0.85, aPos.x * 0.7 + depth * 0.5));',
    '  col = mix(col, uColC, smoothstep(0.1, 0.46, p.y) * 0.8);',
    '  col = mix(col, uColBad, broken);',
    '  float k = (p.x - 11.0 * sin(uTime * 0.11)) / 3.2;',
    '  float alpha = smoothstep(0.0, 0.1, aPos.x) * (1.0 - smoothstep(0.9, 1.0, aPos.x));',
    '  alpha *= mix(0.85, 0.42, pow(depth, 0.7)) * smoothstep(0.0, 0.06, depth);',
    '  alpha *= 0.62 + 0.9 * exp(-k * k);',
    '  alpha *= 1.0 + broken * 0.5;',
    '  vSide = aPos.y;',
    '  vColor = col;',
    '  vAlpha = alpha * uFade;',
    '  vPulse = pulse;',
    '}',
  ].join('\n');

  var STRAND_FRAGMENT = [
    'precision mediump float;',
    'uniform vec3 uColOk;',
    'varying float vSide;',
    'varying vec3 vColor;',
    'varying float vAlpha;',
    'varying float vPulse;',
    'void main() {',
    '  float d = vSide * vSide;',
    '  float glow = exp(-d * 26.0) + exp(-d * 3.2) * 0.3;',
    '  float a = glow * vAlpha * (1.0 - smoothstep(0.7, 1.0, d));',
    '  vec3 col = mix(vColor, uColOk, vPulse) * (1.0 + vPulse * 1.4);',
    '  gl_FragColor = vec4(col * a, a);',
    '}',
  ].join('\n');

  var DOT_VERTEX = [
    'attribute vec4 aDot;',
    'uniform mat4 uView;',
    'uniform float uTime;',
    'uniform float uScale;',
    'uniform float uFade;',
    'uniform vec3 uColA;',
    'uniform vec3 uColB;',
    'varying vec3 vColor;',
    'varying float vAlpha;',
    'void main() {',
    '  vec3 p = aDot.xyz;',
    '  p.y += mod(uTime * (0.05 + aDot.w * 0.08) + aDot.w * 10.0, 4.0) - 1.0;',
    '  p.x += sin(uTime * 0.3 + aDot.w * 30.0) * 0.3;',
    '  vec4 c = uView * vec4(p, 1.0);',
    '  float lift = (p.y + 1.0) / 4.0;',
    '  gl_Position = c;',
    '  gl_PointSize = uScale * (0.6 + aDot.w) / max(c.w, 0.5);',
    '  vAlpha = uFade * 0.55 * smoothstep(0.0, 0.15, lift) * (1.0 - smoothstep(0.6, 1.0, lift));',
    '  vColor = mix(uColA, uColB, aDot.w);',
    '}',
  ].join('\n');

  var DOT_FRAGMENT = [
    'precision mediump float;',
    'varying vec3 vColor;',
    'varying float vAlpha;',
    'void main() {',
    '  vec2 d = gl_PointCoord - 0.5;',
    '  float a = exp(-dot(d, d) * 16.0) * vAlpha;',
    '  gl_FragColor = vec4(vColor * a, a);',
    '}',
  ].join('\n');

  // The same numbers on every visit, so that the field matches its still.
  function random(seed) {
    var state = seed;
    return function () {
      state = (state + 0x6d2b79f5) | 0;
      var t = Math.imul(state ^ (state >>> 15), 1 | state);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  function perspective(fov, aspect, near, far) {
    var f = 1 / Math.tan(fov / 2);
    return [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0];
  }

  function lookAt(eye, target) {
    var zx = eye[0] - target[0];
    var zy = eye[1] - target[1];
    var zz = eye[2] - target[2];
    var zl = Math.sqrt(zx * zx + zy * zy + zz * zz);
    zx /= zl;
    zy /= zl;
    zz /= zl;
    // x = up (0, 1, 0) cross z
    var xx = zz;
    var xz = -zx;
    var xl = Math.sqrt(xx * xx + xz * xz);
    xx /= xl;
    xz /= xl;
    var yx = zy * xz;
    var yy = zz * xx - zx * xz;
    var yz = -zy * xx;
    return [
      xx, yx, zx, 0,
      0, yy, zy, 0,
      xz, yz, zz, 0,
      -(xx * eye[0] + xz * eye[2]), -(yx * eye[0] + yy * eye[1] + yz * eye[2]), -(zx * eye[0] + zy * eye[1] + zz * eye[2]), 1,
    ];
  }

  function multiply(a, b) {
    var out = new Float32Array(16);
    for (var column = 0; column < 4; column++) {
      for (var row = 0; row < 4; row++) {
        var sum = 0;
        for (var k = 0; k < 4; k++) {
          sum += a[k * 4 + row] * b[column * 4 + k];
        }
        out[column * 4 + row] = sum;
      }
    }
    return out;
  }

  // The drawing. It runs where the canvas is: in the worker, or in the page.
  // `first` and every later message say where the page stands, `tell` takes
  // 'shown', 'hidden' or 'none', and what comes back takes the next message.
  // `self` is the worker there and the window here: both have the frame
  // timer and the clock.
  function field(canvas, first, tell) {
    var reduce = first.setup.reduce;
    var STRANDS = first.setup.touch ? 34 : 60;
    var SEGMENTS = first.setup.touch ? 72 : 120;
    var DOTS = first.setup.touch ? 36 : 84;
    var colors = first.setup.colors;
    var scale = first.setup.scale;

    var gl = null;
    var strands = null;
    var dots = null;
    var time = START;
    var last = 0;
    var frameId = 0;
    var running = false;
    var started = false;
    var shown = false;
    var bad = 0;
    var badTarget = 0;
    var shock = 0;
    var fade = reduce ? 1 : 0;
    var aimX = 0;
    var aimY = 0;
    var lookX = 0;
    var lookY = 0;
    var slow = 0;
    var counted = 0;
    var spent = 0;
    // The size of the canvas on the page, in CSS pixels.
    var width = 1;
    var height = 1;
    // Where the far edge of the field stands while the hero is in the window:
    // 0 is the top of the window and 1 its foot.
    var floor = 0.66;
    // How far the page has moved through the hero and the demo, from 0 to 1,
    // and how far the hero has left the window, from 0 to 1, eased.
    var along = 0;
    var left = 0;

    function program(vertex, fragment, names) {
      var made = gl.createProgram();
      [
        [gl.VERTEX_SHADER, vertex],
        [gl.FRAGMENT_SHADER, fragment],
      ].forEach(function (part) {
        var shader = gl.createShader(part[0]);
        gl.shaderSource(shader, part[1]);
        gl.compileShader(shader);
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
          throw new Error('shader: ' + gl.getShaderInfoLog(shader));
        }
        gl.attachShader(made, shader);
      });
      gl.linkProgram(made);
      if (!gl.getProgramParameter(made, gl.LINK_STATUS)) {
        throw new Error('program: ' + gl.getProgramInfoLog(made));
      }
      var at = { program: made };
      names.forEach(function (name) {
        at[name] = name.charAt(0) === 'a' ? gl.getAttribLocation(made, name) : gl.getUniformLocation(made, name);
      });
      return at;
    }

    function build() {
      var next = random(20261219);
      var perStrand = (SEGMENTS + 1) * 2;
      var vertices = new Float32Array(STRANDS * perStrand * 6);
      var indices = new Uint16Array(STRANDS * SEGMENTS * 6);
      var v = 0;
      var i = 0;
      for (var s = 0; s < STRANDS; s++) {
        var seed = [s / (STRANDS - 1), next(), next(), next()];
        for (var n = 0; n <= SEGMENTS; n++) {
          for (var side = -1; side <= 1; side += 2) {
            vertices[v++] = n / SEGMENTS;
            vertices[v++] = side;
            vertices[v++] = seed[0];
            vertices[v++] = seed[1];
            vertices[v++] = seed[2];
            vertices[v++] = seed[3];
          }
        }
        for (var m = 0; m < SEGMENTS; m++) {
          var base = s * perStrand + m * 2;
          indices[i++] = base;
          indices[i++] = base + 1;
          indices[i++] = base + 2;
          indices[i++] = base + 1;
          indices[i++] = base + 3;
          indices[i++] = base + 2;
        }
      }
      var cloud = new Float32Array(DOTS * 4);
      for (var d = 0; d < DOTS; d++) {
        cloud[d * 4] = (next() - 0.5) * 16;
        cloud[d * 4 + 1] = 0;
        cloud[d * 4 + 2] = 2 - next() * 11;
        cloud[d * 4 + 3] = next();
      }

      strands = program(STRAND_VERTEX, STRAND_FRAGMENT, ['aPos', 'aSeed', 'uView', 'uSize', 'uTime', 'uBad', 'uShock', 'uWidth', 'uFade', 'uColA', 'uColB', 'uColC', 'uColBad', 'uColOk']);
      strands.vertices = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, strands.vertices);
      gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.STATIC_DRAW);
      strands.indices = gl.createBuffer();
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, strands.indices);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
      strands.count = indices.length;

      dots = program(DOT_VERTEX, DOT_FRAGMENT, ['aDot', 'uView', 'uTime', 'uScale', 'uFade', 'uColA', 'uColB']);
      dots.vertices = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, dots.vertices);
      gl.bufferData(gl.ARRAY_BUFFER, cloud, gl.STATIC_DRAW);

      gl.useProgram(strands.program);
      gl.uniform3fv(strands.uColA, colors.a);
      gl.uniform3fv(strands.uColB, colors.b);
      gl.uniform3fv(strands.uColC, colors.c);
      gl.uniform3fv(strands.uColBad, colors.bad);
      gl.uniform3fv(strands.uColOk, colors.ok);
      gl.useProgram(dots.program);
      gl.uniform3fv(dots.uColA, colors.a);
      gl.uniform3fv(dots.uColB, colors.b);

      gl.disable(gl.DEPTH_TEST);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE);
      gl.clearColor(0, 0, 0, 0);
    }

    function resize() {
      var wide = Math.max(1, Math.round(width * scale));
      var high = Math.max(1, Math.round(height * scale));
      if (canvas.width !== wide || canvas.height !== high) {
        canvas.width = wide;
        canvas.height = high;
      }
      gl.viewport(0, 0, wide, high);
    }

    function render() {
      var aspect = canvas.width / canvas.height;
      // A narrow window gets a wider lens, so that the strands still cross it.
      var fov = Math.min(1.25, 2 * Math.atan(Math.tan(0.34) / Math.min(1, aspect / 1.5)));
      var eye = [lookX * 0.7, 2.8 + along * 1.6 - lookY * 0.25, 6 - along * 0.9];
      // At the top of the page the camera looks out over the field, with the
      // field's far edge under the words. As the hero leaves, the camera tilts
      // down until the field fills the window behind the demo.
      var out = 2.8 - 8 * Math.tan(Math.atan2(2.8, 16) + Math.atan((1 - 2 * floor) * Math.tan(fov / 2)));
      var down = 0.25 - along * 1.4;
      var view = multiply(perspective(fov, aspect, 0.1, 60), lookAt(eye, [0, out + (down - out) * left, -2]));

      gl.clear(gl.COLOR_BUFFER_BIT);

      gl.useProgram(strands.program);
      gl.bindBuffer(gl.ARRAY_BUFFER, strands.vertices);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, strands.indices);
      gl.enableVertexAttribArray(strands.aPos);
      gl.vertexAttribPointer(strands.aPos, 2, gl.FLOAT, false, 24, 0);
      gl.enableVertexAttribArray(strands.aSeed);
      gl.vertexAttribPointer(strands.aSeed, 4, gl.FLOAT, false, 24, 8);
      gl.uniformMatrix4fv(strands.uView, false, view);
      gl.uniform2f(strands.uSize, canvas.width / 2, canvas.height / 2);
      gl.uniform1f(strands.uTime, time);
      gl.uniform1f(strands.uBad, bad);
      gl.uniform1f(strands.uShock, shock);
      gl.uniform1f(strands.uWidth, 6 * scale);
      gl.uniform1f(strands.uFade, fade * (1 - along * 0.35) * (1 - left * 0.2));
      gl.drawElements(gl.TRIANGLES, strands.count, gl.UNSIGNED_SHORT, 0);
      gl.disableVertexAttribArray(strands.aSeed);

      gl.useProgram(dots.program);
      gl.bindBuffer(gl.ARRAY_BUFFER, dots.vertices);
      gl.enableVertexAttribArray(dots.aDot);
      gl.vertexAttribPointer(dots.aDot, 4, gl.FLOAT, false, 16, 0);
      gl.uniformMatrix4fv(dots.uView, false, view);
      gl.uniform1f(dots.uTime, time);
      gl.uniform1f(dots.uScale, 74 * scale);
      gl.uniform1f(dots.uFade, fade * (1 - along * 0.35));
      gl.drawArrays(gl.POINTS, 0, DOTS);

      if (!shown) {
        shown = true;
        tell('shown');
      }
    }

    function frame(now) {
      frameId = 0;
      if (!running) {
        last = 0;
        return;
      }
      var elapsed = last ? Math.min(0.05, (now - last) / 1000) : 0.016;
      last = now;
      time += elapsed;
      fade = Math.min(1, fade + elapsed / 0.9);
      bad += (badTarget - bad) * (1 - Math.exp(-elapsed * 3.2));
      shock *= Math.exp(-elapsed * 2.4);
      lookX += (aimX - lookX) * (1 - Math.exp(-elapsed * 3));
      lookY += (aimY - lookY) * (1 - Math.exp(-elapsed * 3));

      var before = self.performance.now();
      render();
      // A machine that needs too long per frame gets fewer pixels.
      if (scale > 1 && counted < 90) {
        counted += 1;
        if (counted > 30) {
          spent += self.performance.now() - before;
          slow += elapsed > 0.024 ? 1 : 0;
        }
        if (counted === 90 && (slow > 20 || spent / 60 > 9)) {
          scale = 1;
          resize();
        }
      }
      frameId = self.requestAnimationFrame(frame);
    }

    // Draws now: one frame with reduced motion, the running field otherwise.
    function wake() {
      if (!started) {
        return;
      }
      if (reduce) {
        bad = badTarget;
        render();
      } else if (!frameId && running) {
        frameId = self.requestAnimationFrame(frame);
      }
    }

    function stop() {
      started = false;
      if (frameId) {
        self.cancelAnimationFrame(frameId);
        frameId = 0;
      }
      shown = false;
      tell('hidden');
    }

    function start() {
      try {
        gl = canvas.getContext('webgl', { alpha: true, antialias: false, depth: false, stencil: false, premultipliedAlpha: true, powerPreference: 'high-performance', failIfMajorPerformanceCaveat: true });
        if (!gl || !self.requestAnimationFrame) {
          tell('none');
          return;
        }
        build();
        resize();
        started = true;
        wake();
      } catch (error) {
        stop();
        throw error;
      }
    }

    // Where the page stands now. Only a change of the mode sends the jolt.
    function hear(said) {
      if (said.size) {
        width = said.size[0];
        height = said.size[1];
        floor = said.size[2];
        if (started) {
          resize();
        }
      }
      along = said.place[0];
      left = said.place[1];
      aimX = said.aim[0];
      aimY = said.aim[1];
      if (said.mode !== badTarget) {
        badTarget = said.mode;
        shock = badTarget && !reduce ? 1 : 0;
      }
      running = said.run;
      wake();
    }

    canvas.addEventListener('webglcontextlost', function (event) {
      event.preventDefault();
      stop();
    });
    canvas.addEventListener('webglcontextrestored', function () {
      start();
    });

    hear(first);
    start();
    return hear;
  }

  // In the worker: the first message brings the canvas, the later ones say
  // what changed. What goes back is one of the three words, nothing else.
  if (typeof document === 'undefined') {
    var drawn = null;
    self.onmessage = function (event) {
      if (event.data.canvas) {
        drawn = field(event.data.canvas, event.data, function (what) {
          self.postMessage(what);
        });
      } else if (drawn) {
        drawn(event.data);
      }
    };
    return;
  }

  // In the page.
  var root = document.documentElement;
  var box = document.querySelector('.field');
  var canvas = box && box.querySelector('.field-canvas');
  var words = document.querySelector('.hero-inner');
  // This file's own address, for the worker.
  var file = document.currentScript && document.currentScript.src;
  if (!canvas || !window.requestAnimationFrame) {
    return;
  }

  var reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  var touch = window.matchMedia('(hover: none), (pointer: coarse)').matches;
  var worker = null;
  var drawing = null;
  var inView = !('IntersectionObserver' in window);
  var mode = 0;
  var aimX = 0;
  var aimY = 0;
  var resized = true;
  var waiting = false;

  function color(name) {
    var written = window.getComputedStyle(root).getPropertyValue(name).trim();
    var value = parseInt(written.slice(1), 16);
    if (!/^#[0-9a-f]{6}$/i.test(written)) {
      throw new Error('no color ' + name);
    }
    return [((value >> 16) & 255) / 255, ((value >> 8) & 255) / 255, (value & 255) / 255];
  }

  // Where the page stands: what the drawing needs and cannot see for itself.
  function state() {
    var zone = box.parentNode.getBoundingClientRect();
    var room = zone.height - window.innerHeight;
    var along = room > 0 ? Math.max(0, Math.min(1, -zone.top / room)) : 0;
    var left = Math.max(0, Math.min(1, -zone.top / (window.innerHeight * 0.85)));
    var said = { place: [along, left * left * (3 - 2 * left)], aim: [aimX, aimY], mode: mode, run: inView && !document.hidden };
    if (resized) {
      resized = false;
      // The far edge of the field stands just under the words of the hero.
      var floor = 0.66;
      if (words && box.clientHeight) {
        floor = Math.max(0.5, Math.min(0.84, (words.getBoundingClientRect().bottom - zone.top) / box.clientHeight + 0.06));
      }
      said.size = [box.clientWidth, box.clientHeight, floor];
    }
    return said;
  }

  function first() {
    var said = state();
    said.setup = {
      reduce: reduce,
      touch: touch,
      scale: Math.min(window.devicePixelRatio || 1, touch ? 1.5 : 2),
      colors: { a: color('--violet'), b: color('--cyan'), c: color('--pink'), bad: color('--bad'), ok: color('--ok') },
    };
    return said;
  }

  // Says it now.
  function say() {
    if (worker) {
      worker.postMessage(state());
    } else if (drawing) {
      drawing(state());
    }
  }

  // Says it once per frame, however often the page scrolls or the pointer
  // moves in that time.
  function soon() {
    if (!waiting) {
      waiting = true;
      window.requestAnimationFrame(function () {
        waiting = false;
        say();
      });
    }
  }

  // The page draws. If a worker had the canvas, the page needs a new one:
  // a canvas that was handed over cannot be taken back.
  function inPage() {
    if (worker) {
      worker.terminate();
      worker = null;
      var fresh = canvas.cloneNode(false);
      canvas.parentNode.replaceChild(fresh, canvas);
      canvas = fresh;
    }
    resized = true;
    drawing = field(canvas, first(), tell);
  }

  function tell(what) {
    if (what === 'shown') {
      root.classList.add('field-on');
      return;
    }
    root.classList.remove('field-on');
    // A worker that cannot draw: the page tries once.
    if (what === 'none' && worker) {
      inPage();
    }
  }

  function start() {
    if (file && window.Worker && canvas.transferControlToOffscreen) {
      try {
        worker = new Worker(file);
        worker.onmessage = function (event) {
          tell(event.data);
        };
        worker.onerror = function () {
          tell('none');
        };
        var said = first();
        said.canvas = canvas.transferControlToOffscreen();
        worker.postMessage(said, [said.canvas]);
        return;
      } catch (error) {
        // No worker here, or no canvas for one: the page draws, below.
      }
    }
    inPage();
  }

  document.addEventListener('briven:mode', function (event) {
    mode = event.detail.mode === 'regressed' ? 1 : 0;
    say();
  });

  if ('IntersectionObserver' in window) {
    new IntersectionObserver(function (entries) {
      inView = entries[entries.length - 1].isIntersecting;
      say();
    }).observe(box);
  }
  document.addEventListener('visibilitychange', say);
  window.addEventListener('resize', function () {
    resized = true;
    say();
  });
  if (!reduce) {
    window.addEventListener('scroll', soon, { passive: true });
  }
  if (!touch && !reduce) {
    window.addEventListener(
      'pointermove',
      function (event) {
        aimX = (event.clientX / window.innerWidth) * 2 - 1;
        aimY = (event.clientY / window.innerHeight) * 2 - 1;
        soon();
      },
      { passive: true }
    );
  }

  // The field waits until the page itself has loaded and is idle.
  function begin() {
    if (window.requestIdleCallback) {
      window.requestIdleCallback(start, { timeout: 1200 });
    } else {
      window.setTimeout(start, 200);
    }
  }
  if (document.readyState === 'complete') {
    begin();
  } else {
    window.addEventListener('load', begin);
  }
})();
