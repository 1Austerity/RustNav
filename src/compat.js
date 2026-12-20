// Funciones de la web que Servo todavía no trae y que las páginas dan por hechas.
//
// Se ejecuta en cada documento antes que los scripts de la página. Solo añade lo que falte, así que
// deja de actuar por sí sola a medida que el motor lo incorpore. No da acceso a nada que la página
// no pudiera hacer ya: todo está construido con funciones normales de la web.
(() => {
  'use strict';
  const W = window;
  const D = document;
  const NAME = (fn, name) => Object.defineProperty(fn, 'name', { value: name, configurable: true });

  /** Añade métodos y propiedades a un objeto, solo los que no estén. */
  const add = (target, members) => {
    if (!target) return;
    const all = Object.getOwnPropertyDescriptors(members);
    for (const key of Object.keys(all)) {
      if (key in target) continue;
      const it = all[key];
      it.enumerable = true;
      it.configurable = true;
      Object.defineProperty(target, key, it);
    }
  };
  const proto = (name) => W[name] && W[name].prototype;
  const expose = (name, value) => {
    if (!(name in W)) {
      Object.defineProperty(W, name, { value, writable: true, configurable: true, enumerable: false });
    }
  };

  // ---------------------------------------------------------------- atributos que se reflejan
  const text = (attr) => ({
    get() { return this.getAttribute(attr) || ''; },
    set(v) { this.setAttribute(attr, v); },
  });
  const flag = (attr) => ({
    get() { return this.hasAttribute(attr); },
    set(v) { this.toggleAttribute(attr, !!v); },
  });
  const oneOf = (attr, values, missing) => ({
    get() {
      const v = (this.getAttribute(attr) || '').toLowerCase();
      return values.includes(v) ? v : missing;
    },
    set(v) { this.setAttribute(attr, v); },
  });
  const url = (attr) => ({
    get() {
      const v = this.getAttribute(attr);
      if (v === null) return '';
      try { return new URL(v, this.baseURI).href; } catch { return v; }
    },
    set(v) { this.setAttribute(attr, v); },
  });
  const reflect = (name, members) => {
    const target = proto(name);
    if (!target) return;
    for (const key of Object.keys(members)) {
      if (key in target) continue;
      Object.defineProperty(target, key, { ...members[key], enumerable: true, configurable: true });
    }
  };
  const priority = oneOf('fetchpriority', ['high', 'low', 'auto'], 'auto');
  const align = { align: text('align') };
  reflect('HTMLElement', {
    autocapitalize: text('autocapitalize'),
    enterKeyHint: oneOf('enterkeyhint', ['enter', 'done', 'go', 'next', 'previous', 'search', 'send'], ''),
    draggable: {
      get() {
        const v = (this.getAttribute('draggable') || '').toLowerCase();
        if (v === 'true' || v === 'false') return v === 'true';
        return this.localName === 'img' || (this.localName === 'a' && this.hasAttribute('href'));
      },
      set(v) { this.setAttribute('draggable', !!v); },
    },
    spellcheck: {
      get() {
        const from = this.closest('[spellcheck]');
        return !from || from.getAttribute('spellcheck').toLowerCase() !== 'false';
      },
      set(v) { this.setAttribute('spellcheck', !!v); },
    },
  });
  reflect('HTMLImageElement', {
    loading: oneOf('loading', ['lazy'], 'eager'),
    decoding: oneOf('decoding', ['sync', 'async'], 'auto'),
    fetchPriority: priority,
    x: { get() { return Math.round(this.getBoundingClientRect().x + W.scrollX); } },
    y: { get() { return Math.round(this.getBoundingClientRect().y + W.scrollY); } },
  });
  reflect('HTMLIFrameElement', {
    allow: text('allow'), scrolling: text('scrolling'), marginWidth: text('marginwidth'),
    marginHeight: text('marginheight'), loading: oneOf('loading', ['lazy'], 'eager'), ...align,
  });
  reflect('HTMLScriptElement', { fetchPriority: priority });
  reflect('HTMLLinkElement', { fetchPriority: priority, as: text('as') });
  reflect('HTMLAnchorElement', { download: text('download'), ping: text('ping') });
  reflect('HTMLAreaElement', {
    download: text('download'), ping: text('ping'), alt: text('alt'), coords: text('coords'),
    shape: text('shape'),
  });
  reflect('HTMLInputElement', { autocomplete: text('autocomplete'), ...align });
  reflect('HTMLSelectElement', { autocomplete: text('autocomplete') });
  reflect('HTMLTextAreaElement', { autocomplete: text('autocomplete') });
  reflect('HTMLMetaElement', { media: text('media') });
  reflect('HTMLBRElement', { clear: text('clear') });
  for (const name of ['HTMLHeadingElement', 'HTMLLegendElement', 'HTMLTableCaptionElement',
    'HTMLTableRowElement', 'HTMLTableSectionElement', 'HTMLTableColElement']) {
    reflect(name, { ...align, vAlign: text('valign') });
  }
  reflect('HTMLTableCellElement', {
    ...align, vAlign: text('valign'), scope: text('scope'), abbr: text('abbr'),
    headers: text('headers'), noWrap: flag('nowrap'),
  });
  reflect('HTMLTableElement', { border: text('border'), summary: text('summary') });
  reflect('HTMLObjectElement', { data: url('data'), name: text('name'), ...align });
  reflect('HTMLEmbedElement', { src: url('src'), type: text('type'), name: text('name') });
  reflect('HTMLLIElement', { type: text('type') });
  reflect('HTMLOListElement', {
    start: {
      get() {
        const v = parseInt(this.getAttribute('start'), 10);
        return Number.isNaN(v) ? 1 : v;
      },
      set(v) { this.setAttribute('start', Math.trunc(v) || 0); },
    },
    type: text('type'), reversed: flag('reversed'), compact: flag('compact'),
  });
  reflect('HTMLVideoElement', {
    playsInline: flag('playsinline'), disablePictureInPicture: flag('disablepictureinpicture'),
  });
  reflect('HTMLMediaElement', { disableRemotePlayback: flag('disableremoteplayback') });
  for (const name of ['HTMLTemplateElement', 'HTMLOutputElement']) {
    if (name === 'HTMLOutputElement') reflect(name, { htmlFor: text('for') });
  }

  // ---------------------------------------------------------------- elementos y documento
  add(proto('Element'), {
    checkVisibility(options = {}) {
      if (!this.isConnected) return false;
      if (!this.getClientRects().length && getComputedStyle(this).display !== 'contents') {
        // Sin caja: o no se dibuja, o es un elemento inline vacío.
        for (let e = this; e; e = e.parentElement || (e.getRootNode().host ?? null)) {
          if (getComputedStyle(e).display === 'none') return false;
        }
        if (getComputedStyle(this).display === 'contents') return false;
      }
      const style = getComputedStyle(this);
      if ((options.checkVisibilityCSS || options.visibilityProperty) && style.visibility !== 'visible') {
        return false;
      }
      if (options.checkOpacity || options.opacityProperty) {
        for (let e = this; e; e = e.parentElement) if (getComputedStyle(e).opacity === '0') return false;
      }
      return true;
    },
    scrollIntoViewIfNeeded(center = true) {
      const r = this.getBoundingClientRect();
      if (r.top < 0 || r.left < 0 || r.bottom > W.innerHeight || r.right > W.innerWidth) {
        const where = center ? 'center' : 'nearest';
        this.scrollIntoView({ block: where, inline: where });
      }
    },
  });
  const full = proto('Element');
  if (full && full.requestFullscreen) {
    add(full, {
      webkitRequestFullscreen() { return this.requestFullscreen(); },
      webkitRequestFullScreen() { return this.requestFullscreen(); },
    });
    add(proto('Document'), {
      webkitExitFullscreen() { return this.exitFullscreen(); },
      webkitCancelFullScreen() { return this.exitFullscreen(); },
      get webkitFullscreenElement() { return this.fullscreenElement; },
      get webkitCurrentFullScreenElement() { return this.fullscreenElement; },
      get webkitFullscreenEnabled() { return this.fullscreenEnabled; },
      get webkitIsFullScreen() { return !!this.fullscreenElement; },
    });
  }
  add(proto('Document'), {
    get pictureInPictureEnabled() { return false; },
    get pictureInPictureElement() { return null; },
    get webkitHidden() { return this.hidden; },
    get webkitVisibilityState() { return this.visibilityState; },
    get prerendering() { return false; },
    get wasDiscarded() { return false; },
    get designMode() { return designModes.get(this) || 'off'; },
    set designMode(v) {
      const mode = String(v).toLowerCase();
      if (mode !== 'on' && mode !== 'off') return;
      designModes.set(this, mode);
      if (this.body) this.body.contentEditable = mode === 'on' ? 'true' : 'inherit';
    },
    hasStorageAccess() { return Promise.resolve(true); },
    requestStorageAccess() { return Promise.resolve(); },
  });
  const designModes = new WeakMap();
  add(proto('Selection'), {
    get baseNode() { return this.anchorNode; },
    get baseOffset() { return this.anchorOffset; },
    get extentNode() { return this.focusNode; },
    get extentOffset() { return this.focusOffset; },
  });

  // ---------------------------------------------------------------- eventos
  if (proto('MouseEvent')) {
    add(MouseEvent.prototype, {
      get webkitMovementX() { return this.movementX; },
      get webkitMovementY() { return this.movementY; },
      get layerX() { return this.offsetX; },
      get layerY() { return this.offsetY; },
      get fromElement() { return this.type === 'mouseover' || this.type === 'mouseenter' ? this.relatedTarget : this.target; },
      get toElement() { return this.type === 'mouseout' || this.type === 'mouseleave' ? this.relatedTarget : this.target; },
    });
  }
  if (proto('MouseEvent')) {
    expose('DragEvent', class DragEvent extends MouseEvent {
      #data;
      constructor(type, init = {}) { super(type, init); this.#data = init.dataTransfer || null; }
      get dataTransfer() { return this.#data; }
    });
  }

  // ---------------------------------------------------------------- ventana y navegador
  const orientation = new EventTarget();
  Object.defineProperties(orientation, {
    type: { get: () => (W.screen.width >= W.screen.height ? 'landscape-primary' : 'portrait-primary'), enumerable: true },
    angle: { get: () => 0, enumerable: true },
    onchange: { value: null, writable: true, enumerable: true },
    lock: { value: () => Promise.reject(new DOMException('Not supported', 'NotSupportedError')) },
    unlock: { value: () => {} },
  });
  add(proto('Screen'), {
    get orientation() { return orientation; },
    get availLeft() { return 0; },
    get availTop() { return 0; },
    get isExtended() { return false; },
  });
  let restoration = 'auto';
  add(proto('History'), {
    get scrollRestoration() { return restoration; },
    set scrollRestoration(v) { if (v === 'auto' || v === 'manual') restoration = v; },
  });
  add(proto('Navigator'), {
    get maxTouchPoints() { return 0; },
    get webdriver() { return false; },
    get doNotTrack() { return null; },
    vibrate() { return false; },
    getGamepads() { return [null, null, null, null]; },
  });
  const bar = () => Object.freeze({ visible: true });
  add(W, {
    get crossOriginIsolated() { return false; },
    get originAgentCluster() { return false; },
    menubar: bar(), toolbar: bar(), locationbar: bar(), personalbar: bar(), scrollbars: bar(), statusbar: bar(),
    print() {},
    find() { return false; },
    webkitRequestAnimationFrame: (f) => W.requestAnimationFrame(f),
    webkitCancelAnimationFrame: (id) => W.cancelAnimationFrame(id),
    WebKitMutationObserver: W.MutationObserver,
  });
  // Turnos con nombre. Se reparten dentro de cada documento, no entre pestañas.
  if (W.isSecureContext && !('locks' in navigator)) {
    const held = [];
    const queue = [];
    class Lock {
      constructor(name, mode) {
        Object.defineProperties(this, {
          name: { value: name, enumerable: true },
          mode: { value: mode, enumerable: true },
        });
      }
    }
    const free = (name, mode) => !held.some((h) => h.lock.name === name && (mode === 'exclusive' || h.lock.mode === 'exclusive'));
    const grant = (entry) => {
      const lock = new Lock(entry.name, entry.mode);
      const mine = { lock, reject: entry.reject };
      held.push(mine);
      const release = () => {
        const at = held.indexOf(mine);
        if (at >= 0) held.splice(at, 1);
        advance();
      };
      Promise.resolve().then(() => entry.callback(lock)).then(
        (value) => { release(); entry.resolve(value); },
        (error) => { release(); entry.reject(error); },
      );
    };
    const advance = () => {
      const waiting = new Set();
      for (const entry of [...queue]) {
        if (!waiting.has(entry.name) && free(entry.name, entry.mode)) {
          queue.splice(queue.indexOf(entry), 1);
          grant(entry);
        } else {
          waiting.add(entry.name);
        }
      }
    };
    class LockManager {
      request(name, options, callback) {
        if (typeof options === 'function') { callback = options; options = {}; }
        const { mode = 'exclusive', ifAvailable = false, steal = false, signal } = options || {};
        name = String(name);
        return new Promise((resolve, reject) => {
          if (typeof callback !== 'function') throw new TypeError('A callback is required');
          if (name.startsWith('-')) throw new DOMException('Invalid lock name', 'NotSupportedError');
          if (signal && signal.aborted) throw signal.reason;
          const entry = { name, mode, callback, resolve, reject };
          if (steal) {
            for (const h of held.filter((it) => it.lock.name === name)) {
              held.splice(held.indexOf(h), 1);
              h.reject(new DOMException('The lock was stolen', 'AbortError'));
            }
            grant(entry);
            return;
          }
          if (ifAvailable && (!free(name, mode) || queue.some((it) => it.name === name))) {
            Promise.resolve().then(() => callback(null)).then(resolve, reject);
            return;
          }
          queue.push(entry);
          if (signal) {
            signal.addEventListener('abort', () => {
              const at = queue.indexOf(entry);
              if (at >= 0) { queue.splice(at, 1); reject(signal.reason); advance(); }
            }, { once: true });
          }
          advance();
        });
      }
      query() {
        const info = (it) => ({ name: it.name, mode: it.mode, clientId: '' });
        return Promise.resolve({ held: held.map((h) => info(h.lock)), pending: queue.map(info) });
      }
    }
    expose('Lock', Lock);
    expose('LockManager', LockManager);
    add(proto('Navigator'), { get locks() { return manager; } });
    const manager = new LockManager();
  }

  // ---------------------------------------------------------------- piezas que se consultan
  if (W.isSecureContext) {
    expose('ServiceWorkerRegistration', class ServiceWorkerRegistration extends EventTarget {
      constructor() { throw new TypeError('Illegal constructor'); }
    });
  }
  add(proto('PerformanceResourceTiming'), {
    get renderBlockingStatus() { return 'non-blocking'; },
    get responseStatus() { return 0; },
    get deliveryType() { return ''; },
    get firstInterimResponseStart() { return 0; },
  });
  // El motor no sabe pasar un lienzo a otro hilo: la llamada existe, pero siempre falla. Sin ella
  // las páginas dibujan en el hilo principal, que sí funciona.
  if (proto('HTMLCanvasElement')) delete HTMLCanvasElement.prototype.transferControlToOffscreen;

  // ---------------------------------------------------------------- fuentes, vídeo y sonido
  const fontSet = D.fonts && Object.getPrototypeOf(D.fonts);
  add(fontSet, {
    check(font) {
      const families = String(font).replace(/^.*?\d[\w.%]*(?:\/\S+)?\s+/, '').split(',')
        .map((f) => f.trim().replace(/^["']|["']$/g, '').toLowerCase());
      for (const face of this) {
        if (families.includes(face.family.replace(/^["']|["']$/g, '').toLowerCase()) && face.status !== 'loaded') {
          return false;
        }
      }
      return true;
    },
  });
  if (proto('HTMLVideoElement')) {
    const frames = new WeakMap();
    let nextId = 1;
    const pending = new Map();
    add(HTMLVideoElement.prototype, {
      requestVideoFrameCallback(callback) {
        const id = nextId++;
        const started = this.currentTime;
        const look = (now) => {
          if (!pending.has(id)) return;
          if (this.currentTime === started && !(this.readyState >= 2 && this.seeking === false && this.paused && !frames.has(this))) {
            pending.set(id, requestAnimationFrame(look));
            return;
          }
          pending.delete(id);
          const count = (frames.get(this) || 0) + 1;
          frames.set(this, count);
          callback(now, {
            presentationTime: now, expectedDisplayTime: now, width: this.videoWidth, height: this.videoHeight,
            mediaTime: this.currentTime, presentedFrames: count,
          });
        };
        pending.set(id, requestAnimationFrame(look));
        return id;
      },
      cancelVideoFrameCallback(id) {
        cancelAnimationFrame(pending.get(id));
        pending.delete(id);
      },
      getVideoPlaybackQuality() {
        const total = Math.round(this.currentTime * 30);
        return { creationTime: performance.now(), totalVideoFrames: total, droppedVideoFrames: 0, corruptedVideoFrames: 0 };
      },
      get webkitDecodedFrameCount() { return Math.round(this.currentTime * 30); },
      get webkitDroppedFrameCount() { return 0; },
    });
  }
  add(proto('HTMLMediaElement'), {
    get preservesPitch() { return true; },
    set preservesPitch(_) {},
    get sinkId() { return ''; },
    get mediaKeys() { return null; },
  });

  // Sonido que genera la propia página, trozo a trozo: emuladores y juegos antiguos. Cada trozo se
  // pide un poco antes de que haga falta y se encadena con el anterior sin dejar hueco.
  if (proto('BaseAudioContext') && !('createScriptProcessor' in BaseAudioContext.prototype)) {
    class AudioProcessingEvent extends Event {
      #init;
      constructor(type, init) { super(type, init); this.#init = init; }
      get playbackTime() { return this.#init.playbackTime; }
      get inputBuffer() { return this.#init.inputBuffer; }
      get outputBuffer() { return this.#init.outputBuffer; }
    }
    const processors = new WeakSet();
    class ScriptProcessorNode extends AudioNode {
      static [Symbol.hasInstance](value) { return processors.has(value); }
    }
    expose('AudioProcessingEvent', AudioProcessingEvent);
    expose('ScriptProcessorNode', ScriptProcessorNode);
    const { connect, disconnect } = AudioNode.prototype;
    add(BaseAudioContext.prototype, {
      createScriptProcessor(bufferSize = 0, inputs = 2, outputs = 2) {
        const size = bufferSize || 2048;
        if (![256, 512, 1024, 2048, 4096, 8192, 16384].includes(size) || (!inputs && !outputs)) {
          throw new DOMException('Invalid buffer size or channel count', 'IndexSizeError');
        }
        const context = this;
        const rate = context.sampleRate;
        // Lo que se conecta a este nodo entra por `input`; lo que genera la página sale por `output`.
        const input = context.createGain();
        const output = context.createGain();
        let analysers = null;
        const listen = () => {
          const splitter = context.createChannelSplitter(inputs);
          const silence = context.createGain();
          silence.gain.value = 0;
          connect.call(input, splitter);
          analysers = Array.from({ length: inputs }, (_, channel) => {
            const analyser = context.createAnalyser();
            analyser.fftSize = size;
            splitter.connect(analyser, channel);
            analyser.connect(silence);
            return analyser;
          });
          silence.connect(output);
        };
        let handler = null;
        let frame = 0;
        let timer = 0;
        const fill = () => {
          const inputBuffer = context.createBuffer(inputs || 1, size, rate);
          if (analysers) analysers.forEach((a, i) => a.getFloatTimeDomainData(inputBuffer.getChannelData(i)));
          const outputBuffer = context.createBuffer(outputs || 1, size, rate);
          const playbackTime = frame / rate;
          input.dispatchEvent(new AudioProcessingEvent('audioprocess', { playbackTime, inputBuffer, outputBuffer }));
          if (outputs) {
            const source = context.createBufferSource();
            source.buffer = outputBuffer;
            source.connect(output);
            source.start(playbackTime);
          }
          frame += size;
        };
        const ahead = Math.max(2 * size, Math.round(rate * 0.07));
        const step = () => {
          if (context.state === 'closed') { stop(); return; }
          if (context.state !== 'running') return;
          const now = Math.ceil(context.currentTime * rate);
          // Se quedó atrás (pestaña dormida, página atascada): se sigue desde ahora.
          if (frame < now) frame = now + Math.round(rate * 0.01);
          for (let i = 0; i < 8 && frame < now + ahead; i++) fill();
        };
        const start = () => {
          if (!timer && !(W.OfflineAudioContext && context instanceof OfflineAudioContext)) {
            timer = setInterval(step, Math.max(5, Math.min(20, size / rate * 500)));
          }
        };
        const stop = () => { clearInterval(timer); timer = 0; };
        Object.defineProperties(input, {
          bufferSize: { value: size, enumerable: true },
          onaudioprocess: {
            get: () => handler,
            set(value) {
              if (handler) input.removeEventListener('audioprocess', handler);
              handler = typeof value === 'function' ? value : null;
              if (handler) input.addEventListener('audioprocess', handler);
            },
            enumerable: true,
          },
          connect: {
            value(...target) {
              if (inputs && !analysers) listen();
              start();
              return connect.apply(output, target);
            },
          },
          disconnect: {
            value(...target) {
              if (!target.length) stop();
              return disconnect.apply(output, target);
            },
          },
        });
        processors.add(input);
        return input;
      },
    });
  }

  // ---------------------------------------------------------------- lienzo
  for (const name of ['CanvasRenderingContext2D', 'OffscreenCanvasRenderingContext2D']) {
    const target = proto(name);
    if (!target) continue;
    // Se guardan para que la página lea lo que escribió, aunque no cambien el dibujo.
    const stored = new WeakMap();
    const keep = (key, initial) => {
      if (key in target) return;
      Object.defineProperty(target, key, {
        get() { return (stored.get(this) || {})[key] ?? initial; },
        set(v) { stored.set(this, { ...stored.get(this), [key]: String(v) }); },
        enumerable: true, configurable: true,
      });
    };
    keep('imageSmoothingQuality', 'low');
    keep('fontKerning', 'auto');
    keep('fontStretch', 'normal');
    keep('fontVariantCaps', 'normal');
    keep('textRendering', 'auto');
    keep('letterSpacing', '0px');
    keep('wordSpacing', '0px');
    add(target, {
      isContextLost() { return false; },
      drawFocusIfNeeded() {},
    });
  }

  // ---------------------------------------------------------------- SVG
  const svg = proto('SVGElement');
  const graphics = proto('SVGGraphicsElement');
  if (!svg || !graphics || 'getBBox' in graphics) return;

  const isSvg = (e) => e instanceof SVGElement;
  const viewportOf = (e) => {
    for (let p = e.parentNode; p && isSvg(p); p = p.parentNode) if (p.localName === 'svg') return p;
    return null;
  };
  const numbers = (value) => (String(value).match(/[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?/gi) || []).map(Number);
  const viewBoxOf = (e) => {
    const box = numbers(e.getAttribute('viewBox') || '');
    return box.length === 4 ? box : null;
  };
  const sizeOf = (e) => {
    const box = viewBoxOf(e);
    if (box) return [box[2], box[3]];
    const rect = Element.prototype.getBoundingClientRect.call(e);
    return [lengthOf(e, 'width', 'x', rect.width || 300), lengthOf(e, 'height', 'y', rect.height || 150)];
  };
  const UNITS = { px: 1, pt: 4 / 3, pc: 16, in: 96, cm: 96 / 2.54, mm: 96 / 25.4, q: 96 / 101.6 };
  const CODES = ['', '', '%', 'em', 'ex', 'px', 'cm', 'mm', 'in', 'pt', 'pc'];
  const splitLength = (value) => {
    const m = /^\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)\s*([a-z%]*)\s*$/i.exec(value || '');
    return m ? [Number(m[1]), m[2].toLowerCase()] : null;
  };
  const toPixels = (element, number, unit, axis) => {
    if (!unit) return number;
    if (unit in UNITS) return number * UNITS[unit];
    if (unit === '%') {
      const view = viewportOf(element);
      if (!view) {
        const rect = Element.prototype.getBoundingClientRect.call(element);
        return axis === 'y' ? rect.height : rect.width;
      }
      const [w, h] = sizeOf(view);
      return number / 100 * (axis === 'x' ? w : axis === 'y' ? h : Math.hypot(w, h) / Math.SQRT2);
    }
    const root = unit === 'rem' ? D.documentElement : element;
    const size = parseFloat(getComputedStyle(root).fontSize) || 16;
    return number * size * (unit === 'ex' || unit === 'ch' ? 0.5 : 1);
  };
  const lengthOf = (element, attr, axis, missing = 0) => {
    const parts = splitLength(element.getAttribute(attr));
    if (parts) return toPixels(element, parts[0], parts[1], axis);
    return missing;
  };

  class SVGLength {
    #element; #attr; #axis; #missing; #value;
    constructor(element, attr, axis, missing) {
      this.#element = element; this.#attr = attr; this.#axis = axis; this.#missing = missing; this.#value = '0';
    }
    #parts() {
      const raw = this.#element ? this.#element.getAttribute(this.#attr) : this.#value;
      return splitLength(raw) || splitLength(String(this.#missing ?? 0)) || [0, ''];
    }
    #write(value) {
      if (this.#element) this.#element.setAttribute(this.#attr, value); else this.#value = String(value);
    }
    get unitType() { const i = CODES.lastIndexOf(this.#parts()[1]); return i > 1 ? i : 1; }
    get value() {
      const [n, unit] = this.#parts();
      return this.#element ? toPixels(this.#element, n, unit, this.#axis) : n * (UNITS[unit] || 1);
    }
    set value(v) { this.#write(v); }
    get valueInSpecifiedUnits() { return this.#parts()[0]; }
    set valueInSpecifiedUnits(v) { this.#write(v + this.#parts()[1]); }
    get valueAsString() { return this.#parts().join(''); }
    set valueAsString(v) { this.#write(v); }
    newValueSpecifiedUnits(type, v) { this.#write(v + (CODES[type] || '')); }
    convertToSpecifiedUnits(type) {
      const unit = CODES[type] || '';
      this.#write(this.value / (UNITS[unit] || 1) + unit);
    }
  }
  CODES.forEach((_, i) => {
    const key = ['UNKNOWN', 'NUMBER', 'PERCENTAGE', 'EMS', 'EXS', 'PX', 'CM', 'MM', 'IN', 'PT', 'PC'][i];
    SVGLength['SVG_LENGTHTYPE_' + key] = i;
    SVGLength.prototype['SVG_LENGTHTYPE_' + key] = i;
  });
  const animated = (name) => NAME(class {
    #get;
    constructor(get) { this.#get = get; }
    get baseVal() { return this.#get(); }
    get animVal() { return this.#get(); }
  }, name);
  const SVGAnimatedLength = animated('SVGAnimatedLength');
  const SVGAnimatedRect = animated('SVGAnimatedRect');
  const SVGAnimatedTransformList = animated('SVGAnimatedTransformList');
  const SVGAnimatedPreserveAspectRatio = animated('SVGAnimatedPreserveAspectRatio');
  class SVGAnimatedString {
    #element; #attr;
    constructor(element, attr) { this.#element = element; this.#attr = attr; }
    get baseVal() { return this.#element.getAttribute(this.#attr) || ''; }
    set baseVal(v) { this.#element.setAttribute(this.#attr, v); }
    get animVal() { return this.baseVal; }
  }
  const same = new WeakMap();
  const cached = (element, key, make) => {
    let all = same.get(element);
    if (!all) same.set(element, all = {});
    return all[key] || (all[key] = make());
  };
  const lengths = (name, members) => {
    const target = proto(name);
    if (!target) return;
    for (const [key, [axis, missing]] of Object.entries(members)) {
      if (key in target) continue;
      Object.defineProperty(target, key, {
        get() {
          return cached(this, key, () => {
            const value = new SVGLength(this, key, axis, missing);
            return new SVGAnimatedLength(() => value);
          });
        },
        enumerable: true, configurable: true,
      });
    }
  };
  const boxed = { x: ['x'], y: ['y'], width: ['x'], height: ['y'] };
  lengths('SVGSVGElement', { x: ['x'], y: ['y'], width: ['x', '100%'], height: ['y', '100%'] });
  lengths('SVGRectElement', { ...boxed, rx: ['x'], ry: ['y'] });
  lengths('SVGImageElement', boxed);
  lengths('SVGUseElement', boxed);
  lengths('SVGPatternElement', boxed);
  lengths('SVGCircleElement', { cx: ['x'], cy: ['y'], r: ['r'] });
  lengths('SVGEllipseElement', { cx: ['x'], cy: ['y'], rx: ['x'], ry: ['y'] });
  lengths('SVGLineElement', { x1: ['x'], y1: ['y'], x2: ['x'], y2: ['y'] });
  lengths('SVGLinearGradientElement', { x1: ['x'], y1: ['y'], x2: ['x', '100%'], y2: ['y'] });
  lengths('SVGRadialGradientElement', { cx: ['x', '50%'], cy: ['y', '50%'], r: ['r', '50%'] });

  const hrefs = { get href() { return cached(this, 'href', () => new SVGAnimatedString(this, this.hasAttribute('href') ? 'href' : 'xlink:href')); } };
  for (const name of ['SVGUseElement', 'SVGImageElement', 'SVGGradientElement', 'SVGPatternElement']) {
    add(proto(name), hrefs);
  }

  // Transformaciones.
  const matrix = (values) => new DOMMatrix(values);
  const transformPattern = /(matrix|translate|scale|rotate|skewX|skewY)\s*\(([^)]*)\)/g;
  const parseTransforms = (value) => Array.from(String(value || '').matchAll(transformPattern), ([, kind, args]) => {
    const a = numbers(args);
    const result = matrix();
    switch (kind) {
      case 'matrix': return [1, matrix(a.length === 6 ? a : undefined), 0];
      case 'translate': return [2, result.translateSelf(a[0] || 0, a[1] || 0), 0];
      case 'scale': return [3, result.scaleSelf(a[0] ?? 1, a[1] ?? a[0] ?? 1), 0];
      case 'rotate':
        return [4, result.translateSelf(a[1] || 0, a[2] || 0).rotateSelf(a[0] || 0)
          .translateSelf(-(a[1] || 0), -(a[2] || 0)), a[0] || 0];
      case 'skewX': return [5, result.skewXSelf(a[0] || 0), a[0] || 0];
      default: return [6, result.skewYSelf(a[0] || 0), a[0] || 0];
    }
  });
  const transformOf = (element) => {
    const style = element.style && element.style.transform;
    if (style && style !== 'none') {
      const computed = getComputedStyle(element).transform;
      if (computed && computed !== 'none') return matrix(computed);
    }
    return parseTransforms(element.getAttribute('transform')).reduce((m, t) => m.multiplySelf(t[1]), matrix());
  };
  const write = (m) => `matrix(${m.a} ${m.b} ${m.c} ${m.d} ${m.e} ${m.f})`;
  class SVGTransform {
    constructor(type = 1, m = matrix(), angle = 0, changed = () => {}) {
      Object.defineProperties(this, {
        type: { get: () => type, enumerable: true },
        matrix: { get: () => m, enumerable: true },
        angle: { get: () => angle, enumerable: true },
      });
      const set = (kind, value, degrees = 0) => { type = kind; m = value; angle = degrees; changed(); };
      this.setMatrix = (other) => set(1, DOMMatrix.fromMatrix(other));
      this.setTranslate = (x, y) => set(2, matrix().translateSelf(x, y));
      this.setScale = (x, y) => set(3, matrix().scaleSelf(x, y));
      this.setRotate = (a, x, y) => set(4, matrix().translateSelf(x, y).rotateSelf(a).translateSelf(-x, -y), a);
      this.setSkewX = (a) => set(5, matrix().skewXSelf(a), a);
      this.setSkewY = (a) => set(6, matrix().skewYSelf(a), a);
    }
  }
  ['UNKNOWN', 'MATRIX', 'TRANSLATE', 'SCALE', 'ROTATE', 'SKEWX', 'SKEWY'].forEach((key, i) => {
    SVGTransform['SVG_TRANSFORM_' + key] = i;
    SVGTransform.prototype['SVG_TRANSFORM_' + key] = i;
  });
  class SVGTransformList {
    #element; #attr;
    constructor(element, attr) { this.#element = element; this.#attr = attr; }
    #read() {
      const list = [];
      for (const [type, m, angle] of parseTransforms(this.#element.getAttribute(this.#attr))) {
        list.push(new SVGTransform(type, m, angle, () => this.#save(list)));
      }
      return list;
    }
    #save(list) { this.#element.setAttribute(this.#attr, list.map((t) => write(t.matrix)).join(' ')); }
    get numberOfItems() { return this.#read().length; }
    get length() { return this.#read().length; }
    getItem(i) {
      const it = this.#read()[i];
      if (!it) throw new DOMException('Index out of range', 'IndexSizeError');
      return it;
    }
    clear() { this.#element.removeAttribute(this.#attr); }
    initialize(t) { this.#save([t]); return t; }
    appendItem(t) { this.#save([...this.#read(), t]); return t; }
    insertItemBefore(t, i) { const l = this.#read(); l.splice(i, 0, t); this.#save(l); return t; }
    replaceItem(t, i) { const l = this.#read(); l[i] = t; this.#save(l); return t; }
    removeItem(i) { const l = this.#read(); const [t] = l.splice(i, 1); this.#save(l); return t; }
    createSVGTransformFromMatrix(m) { return new SVGTransform(1, DOMMatrix.fromMatrix(m)); }
    consolidate() {
      const l = this.#read();
      if (!l.length) return null;
      const t = new SVGTransform(1, l.reduce((m, it) => m.multiplySelf(it.matrix), matrix()));
      this.#save([t]);
      return t;
    }
    [Symbol.iterator]() { return this.#read()[Symbol.iterator](); }
  }
  const transformList = (attr) => ({
    get() {
      return cached(this, attr, () => {
        const list = new SVGTransformList(this, attr);
        return new SVGAnimatedTransformList(() => list);
      });
    },
  });
  reflect('SVGGraphicsElement', { transform: transformList('transform') });
  reflect('SVGGradientElement', { gradientTransform: transformList('gradientTransform') });
  reflect('SVGPatternElement', { patternTransform: transformList('patternTransform') });

  // Trazados: se convierten en una lista de puntos.
  const CURVE = 24;
  const flatten = (d) => {
    const runs = [];
    let run = null;
    let x = 0, y = 0, sx = 0, sy = 0, px = 0, py = 0, before = '';
    const start = () => { run = [[x, y]]; runs.push(run); };
    const line = (nx, ny) => { if (!run) start(); x = nx; y = ny; run.push([x, y]); };
    const cubic = (x1, y1, x2, y2, x3, y3) => {
      if (!run) start();
      const x0 = x, y0 = y;
      for (let i = 1; i <= CURVE; i++) {
        const t = i / CURVE, u = 1 - t;
        const a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, e = t * t * t;
        run.push([a * x0 + b * x1 + c * x2 + e * x3, a * y0 + b * y1 + c * y2 + e * y3]);
      }
      x = x3; y = y3;
    };
    const arc = (rx, ry, angle, large, sweep, nx, ny) => {
      rx = Math.abs(rx); ry = Math.abs(ry);
      if (!rx || !ry || (x === nx && y === ny)) { line(nx, ny); return; }
      if (!run) start();
      const phi = angle * Math.PI / 180, cos = Math.cos(phi), sin = Math.sin(phi);
      const dx = (x - nx) / 2, dy = (y - ny) / 2;
      const ax = cos * dx + sin * dy, ay = cos * dy - sin * dx;
      const grow = (ax * ax) / (rx * rx) + (ay * ay) / (ry * ry);
      if (grow > 1) { rx *= Math.sqrt(grow); ry *= Math.sqrt(grow); }
      const den = rx * rx * ay * ay + ry * ry * ax * ax;
      const f = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, (rx * rx * ry * ry - den) / den));
      const bx = f * rx * ay / ry, by = -f * ry * ax / rx;
      const cx = cos * bx - sin * by + (x + nx) / 2, cy = sin * bx + cos * by + (y + ny) / 2;
      const from = Math.atan2((ay - by) / ry, (ax - bx) / rx);
      let turn = Math.atan2((-ay - by) / ry, (-ax - bx) / rx) - from;
      if (sweep && turn < 0) turn += 2 * Math.PI;
      if (!sweep && turn > 0) turn -= 2 * Math.PI;
      const steps = Math.max(4, Math.ceil(Math.abs(turn) / (Math.PI / 24)));
      for (let i = 1; i < steps; i++) {
        const t = from + turn * i / steps;
        run.push([cx + rx * Math.cos(t) * cos - ry * Math.sin(t) * sin, cy + rx * Math.cos(t) * sin + ry * Math.sin(t) * cos]);
      }
      x = nx; y = ny;
      run.push([x, y]);
    };
    const size = { M: 2, L: 2, H: 1, V: 1, C: 6, S: 4, Q: 4, T: 2, A: 7, Z: 0 };
    for (const [, command, rest] of String(d || '').matchAll(/([MLHVCSQTAZ])([^MLHVCSQTAZ]*)/gi)) {
      const kind = command.toUpperCase();
      const relative = command !== kind;
      let args;
      if (kind === 'A') {
        // Las dos banderas pueden ir pegadas al número siguiente.
        args = [];
        const pattern = /\s*,?\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)/iy;
        const bit = /\s*,?\s*([01])/y;
        let at = 0;
        for (let i = 0; ; i++) {
          const use = i % 7 === 3 || i % 7 === 4 ? bit : pattern;
          use.lastIndex = at;
          const m = use.exec(rest);
          if (!m) break;
          args.push(Number(m[1]));
          at = use.lastIndex;
        }
      } else {
        args = numbers(rest);
      }
      if (kind === 'Z') {
        if (run) { x = sx; y = sy; run.push([x, y]); run = null; }
        before = kind;
        continue;
      }
      const n = size[kind];
      for (let i = 0; i + n <= args.length; i += n) {
        const a = args.slice(i, i + n);
        const ox = relative ? x : 0, oy = relative ? y : 0;
        switch (kind) {
          case 'M':
            if (i === 0) { x = ox + a[0]; y = oy + a[1]; sx = x; sy = y; start(); } else line(ox + a[0], oy + a[1]);
            break;
          case 'L': line(ox + a[0], oy + a[1]); break;
          case 'H': line(ox + a[0], y); break;
          case 'V': line(x, oy + a[0]); break;
          case 'C': px = ox + a[2]; py = oy + a[3]; cubic(ox + a[0], oy + a[1], px, py, ox + a[4], oy + a[5]); break;
          case 'S': {
            const smooth = 'CS'.includes(before) && before;
            const cx = smooth ? 2 * x - px : x, cy = smooth ? 2 * y - py : y;
            px = ox + a[0]; py = oy + a[1];
            cubic(cx, cy, px, py, ox + a[2], oy + a[3]);
            break;
          }
          case 'Q': case 'T': {
            let ex, ey;
            if (kind === 'Q') { px = ox + a[0]; py = oy + a[1]; ex = ox + a[2]; ey = oy + a[3]; } else {
              const smooth = 'QT'.includes(before) && before;
              px = smooth ? 2 * x - px : x; py = smooth ? 2 * y - py : y;
              ex = ox + a[0]; ey = oy + a[1];
            }
            cubic(x + 2 / 3 * (px - x), y + 2 / 3 * (py - y), ex + 2 / 3 * (px - ex), ey + 2 / 3 * (py - ey), ex, ey);
            break;
          }
          default: arc(a[0], a[1], a[2], a[3], a[4], ox + a[5], oy + a[6]);
        }
        before = kind;
      }
    }
    return runs;
  };
  const ellipsePath = (cx, cy, rx, ry) => `M${cx + rx} ${cy}A${rx} ${ry} 0 0 1 ${cx} ${cy + ry}A${rx} ${ry} 0 0 1 ${cx - rx} ${cy}`
    + `A${rx} ${ry} 0 0 1 ${cx} ${cy - ry}A${rx} ${ry} 0 0 1 ${cx + rx} ${cy}Z`;
  const pathOf = (e) => {
    const L = (attr, axis) => lengthOf(e, attr, axis);
    switch (e.localName) {
      case 'path': return e.getAttribute('d') || '';
      case 'rect': {
        const x = L('x', 'x'), y = L('y', 'y'), w = L('width', 'x'), h = L('height', 'y');
        return `M${x} ${y}H${x + w}V${y + h}H${x}Z`;
      }
      case 'circle': { const r = L('r', 'r'); return ellipsePath(L('cx', 'x'), L('cy', 'y'), r, r); }
      case 'ellipse': return ellipsePath(L('cx', 'x'), L('cy', 'y'), L('rx', 'x'), L('ry', 'y'));
      case 'line': return `M${L('x1', 'x')} ${L('y1', 'y')}L${L('x2', 'x')} ${L('y2', 'y')}`;
      case 'polygon': return `M${e.getAttribute('points') || ''}Z`;
      case 'polyline': return `M${e.getAttribute('points') || ''}`;
      default: return '';
    }
  };
  let lastPath = null, lastRuns = null;
  const runsOf = (e) => {
    const d = pathOf(e);
    if (d !== lastPath) { lastPath = d; lastRuns = flatten(d); }
    return lastRuns;
  };

  // Texto: se mide con un lienzo.
  let pen = null;
  const measure = (element, value) => {
    const style = getComputedStyle(element);
    pen = pen || D.createElement('canvas').getContext('2d');
    pen.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    const spacing = parseFloat(style.letterSpacing) || 0;
    return { width: pen.measureText(value).width + spacing * value.length, size: parseFloat(style.fontSize) || 16, anchor: style.textAnchor };
  };
  const contentOf = (e) => e.textContent.replace(/\s+/g, ' ').trim();
  const textBox = (e) => {
    const { width, size, anchor } = measure(e, contentOf(e));
    const position = (attr) => {
      for (let p = e; p && isSvg(p) && /^(text|tspan|textPath)$/.test(p.localName); p = p.parentNode) {
        if (p.hasAttribute(attr)) return lengthOf(p, attr, attr);
      }
      return 0;
    };
    let x = position('x') + lengthOf(e, 'dx', 'x');
    const y = position('y') + lengthOf(e, 'dy', 'y');
    if (anchor === 'middle') x -= width / 2;
    if (anchor === 'end') x -= width;
    return [x, y - size * 0.905, x + width, y + size * 0.212];
  };

  const HIDDEN = /^(defs|symbol|clipPath|mask|marker|pattern|linearGradient|radialGradient|filter|title|desc|metadata|style|script)$/;
  const grow = (box, x, y) => {
    if (!box) return [x, y, x, y];
    return [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)];
  };
  const join = (box, other, m) => {
    if (!other) return box;
    for (const [x, y] of [[other[0], other[1]], [other[2], other[1]], [other[0], other[3]], [other[2], other[3]]]) {
      box = grow(box, m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f);
    }
    return box;
  };
  const boxOf = (e, depth = 0) => {
    if (depth > 60) return null;
    switch (e.localName) {
      case 'text': case 'tspan': case 'textPath': return contentOf(e) ? textBox(e) : null;
      case 'image': case 'foreignObject': {
        const x = lengthOf(e, 'x', 'x'), y = lengthOf(e, 'y', 'y');
        return [x, y, x + lengthOf(e, 'width', 'x'), y + lengthOf(e, 'height', 'y')];
      }
      case 'use': {
        const id = (e.getAttribute('href') || e.getAttribute('xlink:href') || '').replace(/^#/, '');
        const target = id && e.getRootNode().getElementById && e.getRootNode().getElementById(id);
        if (!target) return null;
        const m = matrix().translateSelf(lengthOf(e, 'x', 'x'), lengthOf(e, 'y', 'y'));
        return join(null, boxOf(target, depth + 1), target.localName === 'symbol' ? m : m.multiplySelf(transformOf(target)));
      }
      case 'svg': case 'g': case 'a': case 'symbol': case 'switch': case 'defs': {
        let box = null;
        for (const child of e.children) {
          if (!isSvg(child) || HIDDEN.test(child.localName)) continue;
          if (child.getAttribute('display') === 'none' || (child.style && child.style.display === 'none')) continue;
          box = join(box, boxOf(child, depth + 1), transformOf(child));
        }
        return box;
      }
      default: {
        let box = null;
        for (const run of runsOf(e)) for (const [x, y] of run) box = grow(box, x, y);
        return box;
      }
    }
  };
  const toRect = (box) => (box ? new DOMRect(box[0], box[1], box[2] - box[0], box[3] - box[1]) : new DOMRect());

  /** Del sistema de coordenadas interior de un `<svg>` al de la caja donde se dibuja. */
  const viewBoxMatrix = (e, width, height) => {
    const box = viewBoxOf(e);
    const m = matrix();
    if (!box || !box[2] || !box[3]) return m;
    const ratio = e.getAttribute('preserveAspectRatio') || 'xMidYMid meet';
    let sx = width / box[2], sy = height / box[3], tx = 0, ty = 0;
    if (!ratio.includes('none')) {
      sx = sy = ratio.includes('slice') ? Math.max(sx, sy) : Math.min(sx, sy);
      const place = (free, key) => (ratio.includes(key + 'Min') ? 0 : ratio.includes(key + 'Max') ? free : free / 2);
      tx = place(width - box[2] * sx, 'x');
      ty = place(height - box[3] * sy, 'Y');
    }
    return m.translateSelf(tx, ty).scaleSelf(sx, sy).translateSelf(-box[0], -box[1]);
  };
  const innerMatrix = (e, outer) => {
    if (outer) {
      const rect = Element.prototype.getBoundingClientRect.call(e);
      const style = getComputedStyle(e);
      const px = (key) => parseFloat(style[key]) || 0;
      const left = px('borderLeftWidth') + px('paddingLeft'), top = px('borderTopWidth') + px('paddingTop');
      const w = rect.width - left - px('borderRightWidth') - px('paddingRight');
      const h = rect.height - top - px('borderBottomWidth') - px('paddingBottom');
      return [rect.x + left, rect.y + top, viewBoxMatrix(e, w, h)];
    }
    const [w, h] = [lengthOf(e, 'width', 'x', sizeOf(viewportOf(e))[0]), lengthOf(e, 'height', 'y', sizeOf(viewportOf(e))[1])];
    return [lengthOf(e, 'x', 'x'), lengthOf(e, 'y', 'y'), viewBoxMatrix(e, w, h)];
  };
  const matrixTo = (element, toScreen) => {
    let m = matrix();
    for (let e = element; e && isSvg(e); e = e.parentNode) {
      const view = viewportOf(e);
      if (e.localName === 'svg') {
        const [x, y, inner] = innerMatrix(e, !view);
        m = inner.multiply(m);
        if (view || toScreen) m = matrix().translateSelf(x, y).multiplySelf(m);
        if (!toScreen && e !== element) return m;
        if (!view) return m;
      } else {
        m = transformOf(e).multiply(m);
      }
    }
    return m;
  };

  add(svg, {
    get ownerSVGElement() { return viewportOf(this); },
    get viewportElement() { return viewportOf(this); },
  });
  add(graphics, {
    getBBox() { return toRect(boxOf(this)); },
    getCTM() { return this.isConnected ? matrixTo(this, false) : null; },
    getScreenCTM() { return this.isConnected ? matrixTo(this, true) : null; },
    get nearestViewportElement() { return viewportOf(this); },
    get farthestViewportElement() {
      let last = null;
      for (let e = viewportOf(this); e; e = viewportOf(e)) last = e;
      return last;
    },
  });
  // Lo de dentro de un `<svg>` no tiene caja propia en el motor.
  const clientRect = function getBoundingClientRect() {
    if (!viewportOf(this)) return Element.prototype.getBoundingClientRect.call(this);
    if (!this.isConnected) return new DOMRect();
    return toRect(join(null, boxOf(this), matrixTo(this, true)));
  };
  Object.defineProperty(graphics, 'getBoundingClientRect', {
    value: clientRect, writable: true, configurable: true, enumerable: true,
  });
  Object.defineProperty(graphics, 'getClientRects', {
    value: function getClientRects() {
      if (!viewportOf(this)) return Element.prototype.getClientRects.call(this);
      const rect = clientRect.call(this);
      const list = rect.width || rect.height ? [rect] : [];
      list.item = (i) => list[i] || null;
      return list;
    },
    writable: true, configurable: true, enumerable: true,
  });

  add(proto('SVGGeometryElement'), {
    get pathLength() {
      return cached(this, 'pathLength', () => {
        const self = this;
        return { get baseVal() { return Number(self.getAttribute('pathLength')) || 0; }, set baseVal(v) { self.setAttribute('pathLength', v); }, get animVal() { return this.baseVal; } };
      });
    },
    getTotalLength() {
      let total = 0;
      for (const run of runsOf(this)) {
        for (let i = 1; i < run.length; i++) total += Math.hypot(run[i][0] - run[i - 1][0], run[i][1] - run[i - 1][1]);
      }
      return total;
    },
    getPointAtLength(distance) {
      let left = Math.max(0, Number(distance) || 0);
      let last = [0, 0];
      for (const run of runsOf(this)) {
        last = run[0];
        for (let i = 1; i < run.length; i++) {
          const [ax, ay] = run[i - 1], [bx, by] = run[i];
          const step = Math.hypot(bx - ax, by - ay);
          if (step && left <= step) return new DOMPoint(ax + (bx - ax) * left / step, ay + (by - ay) * left / step);
          left -= step;
          last = run[i];
        }
      }
      return new DOMPoint(last[0], last[1]);
    },
    isPointInFill(point = {}) {
      pen = pen || D.createElement('canvas').getContext('2d');
      const rule = getComputedStyle(this).fillRule === 'evenodd' ? 'evenodd' : 'nonzero';
      return pen.isPointInPath(new Path2D(pathOf(this)), point.x || 0, point.y || 0, rule);
    },
    isPointInStroke(point = {}) {
      const near = (parseFloat(getComputedStyle(this).strokeWidth) || 1) / 2;
      const x = point.x || 0, y = point.y || 0;
      return runsOf(this).some((run) => run.some(([bx, by], i) => {
        if (!i) return false;
        const [ax, ay] = run[i - 1];
        const dx = bx - ax, dy = by - ay;
        const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
        return Math.hypot(x - ax - t * dx, y - ay - t * dy) <= near;
      }));
    },
  });

  class SVGPointList {
    #element;
    constructor(element) { this.#element = element; }
    #read() {
      const n = numbers(this.#element.getAttribute('points') || '');
      const list = [];
      for (let i = 0; i + 1 < n.length; i += 2) list.push(new DOMPoint(n[i], n[i + 1]));
      return list;
    }
    #save(list) { this.#element.setAttribute('points', list.map((p) => `${p.x},${p.y}`).join(' ')); }
    get numberOfItems() { return this.#read().length; }
    get length() { return this.#read().length; }
    getItem(i) { return this.#read()[i]; }
    clear() { this.#save([]); }
    initialize(p) { this.#save([p]); return p; }
    appendItem(p) { this.#save([...this.#read(), p]); return p; }
    insertItemBefore(p, i) { const l = this.#read(); l.splice(i, 0, p); this.#save(l); return p; }
    replaceItem(p, i) { const l = this.#read(); l[i] = p; this.#save(l); return p; }
    removeItem(i) { const l = this.#read(); const [p] = l.splice(i, 1); this.#save(l); return p; }
    [Symbol.iterator]() { return this.#read()[Symbol.iterator](); }
  }
  const points = {
    get points() { return cached(this, 'points', () => new SVGPointList(this)); },
    get animatedPoints() { return this.points; },
  };
  add(proto('SVGPolygonElement'), points);
  add(proto('SVGPolylineElement'), points);

  add(proto('SVGTextContentElement'), {
    getComputedTextLength() { return measure(this, contentOf(this)).width; },
    getNumberOfChars() { return contentOf(this).length; },
    getSubStringLength(from, count) { return measure(this, contentOf(this).substr(from, count)).width; },
    getStartPositionOfChar(i) {
      const box = textBox(this);
      return new DOMPoint(box[0] + measure(this, contentOf(this).slice(0, i)).width, box[3]);
    },
    getEndPositionOfChar(i) { return this.getStartPositionOfChar(i + 1); },
    getExtentOfChar(i) {
      const a = this.getStartPositionOfChar(i), b = this.getStartPositionOfChar(i + 1), box = textBox(this);
      return new DOMRect(a.x, box[1], b.x - a.x, box[3] - box[1]);
    },
    getRotationOfChar() { return 0; },
    getCharNumAtPosition(p) {
      for (let i = 0; i < this.getNumberOfChars(); i++) if (this.getEndPositionOfChar(i).x >= p.x) return i;
      return -1;
    },
  });

  // La caja de coordenadas, que las páginas leen y cambian en vivo.
  class SVGRect {
    #element;
    constructor(element) { this.#element = element; }
    #at(i) { return (viewBoxOf(this.#element) || [0, 0, 0, 0])[i]; }
    #set(i, v) {
      const box = viewBoxOf(this.#element) || [0, 0, 0, 0];
      box[i] = v;
      this.#element.setAttribute('viewBox', box.join(' '));
    }
    get x() { return this.#at(0); } set x(v) { this.#set(0, v); }
    get y() { return this.#at(1); } set y(v) { this.#set(1, v); }
    get width() { return this.#at(2); } set width(v) { this.#set(2, v); }
    get height() { return this.#at(3); } set height(v) { this.#set(3, v); }
  }
  const fits = {
    get viewBox() {
      return cached(this, 'viewBox', () => {
        const rect = new SVGRect(this);
        return new SVGAnimatedRect(() => rect);
      });
    },
    get preserveAspectRatio() {
      return cached(this, 'preserveAspectRatio', () => {
        const ratio = () => {
          const v = this.getAttribute('preserveAspectRatio') || 'xMidYMid meet';
          const kinds = ['', 'none', 'xMinYMin', 'xMidYMin', 'xMaxYMin', 'xMinYMid', 'xMidYMid', 'xMaxYMid', 'xMinYMax', 'xMidYMax', 'xMaxYMax'];
          return { align: Math.max(0, kinds.indexOf(v.split(/\s+/)[0])), meetOrSlice: v.includes('slice') ? 2 : 1 };
        };
        return new SVGAnimatedPreserveAspectRatio(ratio);
      });
    },
  };
  for (const name of ['SVGSVGElement', 'SVGSymbolElement', 'SVGPatternElement']) add(proto(name), fits);
  add(proto('SVGSVGElement'), {
    createSVGPoint() { return new DOMPoint(); },
    createSVGRect() { return new DOMRect(); },
    createSVGMatrix() { return matrix(); },
    createSVGNumber() { return { value: 0 }; },
    createSVGLength() { return new SVGLength(); },
    createSVGTransform() { return new SVGTransform(); },
    createSVGTransformFromMatrix(m) { return new SVGTransform(1, DOMMatrix.fromMatrix(m)); },
    getElementById(id) { return this.querySelector('#' + CSS.escape(id)); },
    get currentScale() { return 1; },
    set currentScale(_) {},
    get currentTranslate() { return new DOMPoint(); },
    getIntersectionList() { return this.querySelectorAll('*:not(*)'); },
    getEnclosureList() { return this.querySelectorAll('*:not(*)'); },
    checkIntersection() { return false; },
    checkEnclosure() { return false; },
    deselectAll() {},
    getCurrentTime() { return performance.now() / 1000; },
    setCurrentTime() {},
    pauseAnimations() {},
    unpauseAnimations() {},
    animationsPaused() { return false; },
    suspendRedraw() { return 1; },
    unsuspendRedraw() {},
    unsuspendRedrawAll() {},
    forceRedraw() {},
  });
  for (const [name, value] of Object.entries({
    SVGLength, SVGAnimatedLength, SVGAnimatedRect, SVGAnimatedString, SVGAnimatedTransformList,
    SVGAnimatedPreserveAspectRatio, SVGTransform, SVGTransformList, SVGPointList,
  })) expose(name, value);
})();
