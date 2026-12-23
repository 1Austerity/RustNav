# RustNav — Technical Project Context & Engineering Guidelines

## 1. Project Overview

RustNav is a Windows desktop web browser written in Rust and built on the Servo browser engine.

Its goal is to become a modern, lightweight, high-performance, secure and reliable browser with strong web compatibility, multimedia support, gaming capabilities, privacy features and efficient resource management.

RustNav is not merely a wrapper around Servo. It contains custom integrations, local modifications to Servo components, compatibility implementations, Windows-specific functionality and browser-level features.

The project is developed incrementally using Claude Code with Claude Pro. Development must proceed step by step, prioritizing engineering quality, stability and long-term maintainability over implementation speed.

## 2. Existing Architecture and Implementations

Before modifying anything, inspect and understand the current architecture.

The repository includes:

- Rust-based desktop browser application.
- Servo browser engine with local modifications across multiple vendored crates.
- Custom browser UI and tab management.
- Navigation, bookmarks, history, downloads, private browsing and page search.
- Ad and tracker blocking.
- Custom JavaScript compatibility layer in `src/compat.js`.
- Windows multimedia integration through the `medios/` directory and native decoders, including PlayReady protected content (`claves.rs`, `protegido.rs`).
- Custom mouse capture implementation in `puntero/` for browser games.
- Custom HTTP exception handling in `cifrado/`. Exceptions last until the browser closes and are not written to disk.
- Performance and tab memory management.
- Automated browser integration tests and compatibility test suites.
- Custom packaging and Windows build configuration.

The current local Servo modifications are integrated through Cargo patch configuration. Changes to upstream Servo dependencies must preserve, rebase or intentionally replace existing local patches.

Never assume that an upstream Servo update can be integrated safely without checking all modified crates and dependent components.

## 3. Current Functional Areas

Preserve and improve existing functionality:

### Browser UI and Navigation

- Tab management, pinned tabs, tab search and reopening closed tabs.
- Navigation, history, bookmarks, downloads and page search.
- Private browsing.
- Theme customization and appearance settings.
- Fullscreen and keyboard shortcuts.

### Multimedia

- YouTube, YouTube Shorts, TikTok, Twitch, Dailymotion and Vimeo playback.
- Audio and video integration with Windows decoders.
- Live streaming support.
- Media playback lifecycle and resource management.

### Gaming

- HTML5 games.
- Canvas 2D.
- WebGL and WebGL 2.
- WebAssembly.
- Shared WebAssembly memory and threaded game support.
- Keyboard, mouse and Xbox-style gamepad support.
- Pointer lock and mouse capture.
- Fullscreen gaming.
- Audio and graphics synchronization.
- Persistent game saves and browser storage.
- Stable frame scheduling and responsiveness.

### Web Compatibility

Existing compatibility work includes:

- MediaSource and streaming APIs.
- JavaScript animation controls.
- CSS animation improvements.
- Scheduler APIs.
- requestIdleCallback.
- document.all compatibility.
- Smooth scrolling and scroll-snap.
- Lazy loading.
- Cross-frame fullscreen behavior.
- SVG rendering and serialization.
- CSS layout and sizing fixes.
- Canvas rendering improvements.
- WebGL texture and rendering improvements.
- IndexedDB and storage behavior.
- Form controls and DOM compatibility.

## 4. Primary Engineering Objective

Improve RustNav's general web compatibility and reliability by fixing root causes inside Servo or the appropriate browser component.

Prefer standards-compliant, reusable engine-level solutions over website-specific workarounds.

A compatibility improvement should ideally benefit multiple websites and applications using the same browser API, rendering behavior or underlying implementation.

Avoid user-agent-specific hacks, injected JavaScript workarounds and site-specific exceptions unless they are genuinely necessary and explicitly justified.

## 5. Mandatory Initial Codebase Audit

Before making significant modifications, perform a complete technical audit of the existing project.

Inspect:

- Repository structure and module boundaries.
- Main browser entry point and application lifecycle.
- Servo embedding and configuration.
- Browser UI architecture.
- Navigation and tab lifecycle.
- Network stack and HTTP handling.
- Multimedia integration.
- JavaScript compatibility layer.
- Windows-specific integrations.
- Memory and performance management.
- Error handling and crash recovery.
- Local Servo patches and vendored dependencies.
- Existing automated tests.
- Build and packaging scripts.
- Security-sensitive components.

Identify:

1. Architectural weaknesses.
2. Duplicated or unnecessary code.
3. Potential memory leaks or resource lifecycle problems.
4. Performance bottlenecks.
5. Fragile integrations.
6. Incomplete error handling.
7. Potential concurrency issues.
8. Compatibility gaps.
9. Security vulnerabilities or missing protections.
10. Opportunities for simplification, refactoring and optimization.

Do not rewrite functioning components simply because a different implementation is possible.

Every proposed improvement must have a technical justification and a measurable benefit.

## 6. Testing and Compatibility Strategy

Maintain and expand the existing testing infrastructure.

Use:

- Unit tests.
- Integration tests.
- Browser-level regression tests.
- Web Platform Tests (WPT).
- Minimal reproducible compatibility cases.
- Real-world website testing.
- Multimedia and gaming stress tests.
- Performance and memory benchmarks.

The last complete WPT run has 1421 fully passing test files out of 2724 tested files (see section 13 for its scope and limits). Verify the current baseline before using it for comparisons.

Never claim a compatibility improvement without verifying the relevant test results.

Prioritize zero regressions in previously passing tests.

Expand automated coverage for every important compatibility fix.

## 7. Performance and Resource Efficiency

Investigate opportunities to improve:

- RAM consumption.
- CPU utilization.
- GPU utilization.
- Tab suspension and restoration.
- Background page activity.
- Rendering responsiveness.
- JavaScript scheduling.
- Media decoding.
- WebAssembly memory management.
- WebGL resource lifecycle.
- Browser startup time.
- Navigation and page load latency.
- Long-running gaming sessions.

Do not optimize based on assumptions alone.

Measure performance before and after significant changes.

Avoid sacrificing web compatibility, security or stability for marginal performance gains.

## 8. Security and Reliability

Security and stability are essential requirements.

Review:

- Navigation and URL validation.
- HTTPS and HTTP handling.
- TLS certificate verification.
- Download handling and file validation.
- Browser storage isolation.
- Cookie and privacy behavior.
- Permissions and sensitive APIs.
- Clipboard access.
- Pointer lock and fullscreen permissions.
- Cross-origin behavior.
- Network request handling.
- Memory safety and unsafe Rust.
- Error propagation and crash recovery.
- Tab and page isolation.
- Windows process and sandbox capabilities.

The current Windows configuration does not provide full browser content sandboxing. Treat this as a major security limitation and investigate realistic isolation strategies without breaking Servo's architecture.

Do not disable security checks or weaken standards to make a website or game work.

Do not silently bypass TLS certificate validation, CORS, CSP or origin security restrictions.

Any compatibility exception must be explicit, scoped, documented and reviewed for security implications.

## 9. Known Limitations and Future Development

The README documents the following limitations. Section 14 states which ones the audit confirmed. Verify whether they remain present before planning implementation:

- Protected media only with PlayReady; no Widevine.
- No browser extension system.
- No integrated password manager.
- No geolocation support.
- Incomplete compatibility with complex websites.
- Missing CSS features such as subgrid, vertical text and advanced hyphenation.
- Incomplete scrollbar styling support.
- WebGL limitations in background tabs.
- Some browser games remain unsupported or untested.
- High memory consumption in demanding games.
- Increased bot verification on some websites.
- Missing or incomplete Windows sandbox isolation.

Investigate these limitations in order of importance, feasibility, security and compatibility impact.

Do not promise complete compatibility with Chromium or Firefox unless supported by objective testing.

## 10. Development Workflow

For every significant task:

1. Understand the existing implementation.
2. Identify the root cause or precise requirement.
3. Locate the responsible component.
4. Check official specifications and existing Servo behavior.
5. Evaluate alternative solutions.
6. Propose the smallest robust implementation.
7. Identify potential regressions and security implications.
8. Implement incrementally.
9. Run relevant unit and integration tests.
10. Run WPT and real-world compatibility tests when applicable.
11. Benchmark performance if the change affects resource consumption.
12. Document the implementation and remaining limitations.

Before large changes, present a concise technical plan.

Do not make broad architectural rewrites without clear evidence that they are necessary.

Do not remove existing local Servo patches without understanding their purpose and dependencies.

Do not mark a feature as completed if it has not been tested.

## 11. Code Quality

Use idiomatic Rust and preserve the existing project's conventions.

Prioritize:

- Clear ownership and borrowing.
- Safe concurrency.
- Minimal unnecessary unsafe code.
- Modular architecture.
- Explicit error handling.
- Resource lifecycle correctness.
- Maintainable abstractions.
- Avoidance of duplicated logic.
- Documentation of non-obvious behavior.
- Consistent testing.

Refactor existing code when there is a demonstrable improvement in correctness, maintainability, performance or security.

## 12. Audit Status

The initial audit required by this document was completed on 2026-12-22. Its verified results are in sections 13 to 17. Repeat the affected part of the audit after a Servo update or a large change, and correct those sections instead of adding a second copy.

Wording used below:

- **Verified**: run or measured, with the date or run named.
- **Read**: found by reading the code, not reproduced by a run.
- **Unverified**: not known. Do not present it as fact.

## 13. Verified Project Status (audit of 2026-12-22, updated on 2026-12-23)

### Size and structure

- Own code: about 17,900 lines of Rust. `src/` holds the application, `medios/` Windows media, sound and gamepads, `puntero/` mouse capture, `cifrado/` HTTP exceptions, `src/compat.js` 1,212 lines of injected polyfills.
- `vendor/`: **25** patched crates. About 415 files differ from upstream, roughly +35,700 / -4,800 lines. `vendor/PARCHES.md` lists them file by file, with the first purpose of each, and is generated by `python pruebas/parches.py`. Every file has one; `--comprobar` fails if that stops being true or the inventory is out of date. The largest are `servo-script` (192 files, +20,200), `servo-layout` (43, +7,200), `servo-script-bindings` (77, +1,500), `servo-storage` (6, +1,200), `stylo` (19, +1,100), `servo-net` (11, +1,100).
- Local changes carry the marker `Cambio local de Oxido` (the browser's former name), except in `servo-default-resources` and `stylo_atoms`, which have none.
- Everything runs in **one process**: interface, network, page scripts, layout and decoders.
- `puntero`, `cifrado` and the placement of protected video share global state between engine and application. This works only because there is a single process (see 14.5).

### Tests that exist

- Unit tests: 33 in `src/`, 20 in `medios/`, 1 in `puntero/`, 3 in `cifrado/`, and in the patched crates 7 in `servo-canvas`, 7 in `servo-net`, 19 in `servo-storage` and 4 in `servo-media-audio`. All passed on 2026-12-23.
- 26 browser tests in `tests/`: almacen, animaciones, archivos_locales, descargas, descargas_cortadas, directo, encaje, estilos, fallos, filtros, grabacion, historial, imagenes, imprimir, indices, lienzo, marcos, medidas, memoria_compartida, pantalla, permisos, portapapeles, procesadores, protegido, reposo, tareas.
- `servo-script` and `servo-layout`, the two most modified crates, have almost no unit tests for the local changes. They depend on the browser tests and WPT. The 6 of `servo-layout/printing.rs` cannot run with `cargo test -p servo-layout`, because its test libraries are not in `Cargo.lock`; they pass when that code is copied into a small crate.
- `pruebas/avisos.py` asks osv.dev (which includes RustSec) about the locked versions. On 2026-12-23: 965 packages, 2 published flaws that do not apply here (the reasons are in the script) and 9 unmaintained packages. `.github/workflows/comprobaciones.yml` runs it, the `cifrado` and `puntero` tests and the inventory check. On `master` and every Monday it also builds the browser and runs all its tests. **Unverified:** the workflow has never run, so tests that need sound, a graphics card or PlayReady may fail on GitHub's machines. WPT is still run by hand.

### WPT baseline

- Last complete run (2026-12-23, current tree): **1421 of 2724 files fully passing**, 104,112 subtests, no crashes.
- Do not compare that number with older ones: until 2026-12-23 `corre.py` kept using a browser in which a test had left a pop-up in front, so the next tests ran in a hidden tab without frames and some timed out. With the old `corre.py`, the comparable results are 1296 files and 102,127 subtests (2026-12-22) and 1391 and 103,205 (2026-12-23). The 36 files that got worse between the last two builds were run again and gave the same totals in both.
- 2583 of those files pass in both Firefox and Chrome. 225 of them need WebDriver automation, which the harness lacks. Of the other 2357, 945 still fail in RustNav: these are the real gaps the harness can measure.
- Largest groups of such failures: `html/browsers`, `css/css-grid`, `html/rendering`, `css/css-flexbox`, `html/dom`, `html/semantics`, `css/css-sizing`, `css/cssom-view`, `css/css-overflow`, `html/infrastructure`, `fetch/api`, `css/cssom`.
- `pruebas/wpt/` holds everything needed to repeat it: `lista.txt` (the 2724 files), `base.jsonl.gz` (the last complete result), `interoperables.txt` (files that pass in both Firefox and Chrome) and `faltan.py` (what is missing). `lista-extra.txt` has 335 files outside the measured set. The tests come from `wpt.live`, which changes over time.

### Measurements (2026-12-23, one computer, two samples)

| Page | Private memory | CPU at rest, share of one core |
|---|---|---|
| New tab | 150-156 MB | 0-0.3 % (was 11-15 % before the fixes in 14.2) |
| Empty local page | 178-184 MB | 0-0.3 % |
| example.com | 226-228 MB | 0-0.3 % |
| Wikipedia article | 351-354 MB | 5-9 % (was 9-20 % before the fixes in 14.2) |
| GitHub repository | 519-523 MB | 0-0.3 % |

The window appears in 0.3 to 0.5 s. The executable is 151 MB.

### Closed on 2026-12-22

`requestIdleCallback` timing, the restyle after `CSS.registerProperty()`, local files refused to web pages (14.1) and interface redraw only when due (14.2). All the browser tests, the unit tests, the regression pages and the complete WPT run were checked, and the build was packaged and verified.

### Closed on 2026-12-23

Everything marked 2026-12-23 in section 14: animations, printing queue, persistent `caches`, databases from earlier runs, `history.state`, AudioWorklet, MediaRecorder and the isolation study. The unit tests, the 26 browser tests, the regression pages and the complete WPT run were checked, 16 real sites were opened, and the build was packaged and verified. **Unverified:** the picture of protected video with the final build, because no monitor was connected.

### Strengths to preserve

- Page crashes are contained: the tab reloads, and a second crash within a minute shows an error page (`tests/fallos.rs`).
- HTTPS first, with exceptions only by user click and only until the browser closes. TLS verification is intact.
- Clipboard reading is always denied; writing needs a click. SharedArrayBuffer does not enable cross-origin isolation.
- Downloads: sanitised names, no direct opening of executables, Windows mark of the web, cookies dropped on redirects, no HTTPS to HTTP redirect.
- User data is written atomically, and damaged files are kept aside instead of overwritten.
- Compatibility work sits mostly in the engine and has regression tests.

## 14. Verified Defects and Technical Debt

### 14.1 Security

1. **Fixed on 2026-12-22: web pages could load local files.** Images, scripts, styles, sound, frames and pop-ups from any site could use `file:` addresses, including Windows network paths. `main_fetch` in `vendor/servo-net/fetch/methods.rs` now refuses `file:` unless the request comes from a local page or from the user (`navigation.rs` marks the latter). Upstream Servo 0.9.0 has the same problem, so keep this patch. Test: `archivos_locales`.
2. **High: no content sandbox and a single process.** A memory error in the engine or a decoder exposes everything the user can access. Studied with a prototype on 2026-12-23; the results and the plan are in 14.5.
3. **Fixed on 2026-12-22: permissions were not separated by requester.** `vendor/servo-script/dom/document/permissions_policy.rs` implements Permissions Policy: the `Permissions-Policy` header and the `allow` attribute, computed once per document. Notifications, persistent storage and push, which the standard does not cover, are refused in frames of another origin, as in other browsers, so every prompt comes from the page named in it. Decisions are saved by full origin. Not implemented: violation reports and `document.permissionsPolicy`. A sandboxed frame keeps what `allow` grants to `src` even after navigating itself, which the standard refuses. Test: `permisos`.
4. **Fixed with item 1:** a pop-up still at `about:blank` could be taken to a local file. It was exploitable, and the same test covers it.
5. **Medium:** no update mechanism, code signing, certificate revocation check or malicious-site list.
6. **Low, read:** with developer tools enabled (off by default), any local program can connect to port 7000.

### 14.2 Performance

- **Fixed on 2026-12-22:** the new tab repainted continuously, because `has_requested_repaint()` in egui 0.34 is also true for *delayed* requests. The interface now separates immediate requests from delayed ones. Measured: 12.8 % to 0 % of one core. Test: `reposo`.
- **Fixed on 2026-12-23: idle pages kept using the processor.** The cause was animations of `transform` and `opacity`: every frame rebuilt the display list of the whole page. `vendor/servo-layout/display_list/composited.rs` now sends only the new values to WebRender when nothing else changed, through `UpdateCompositedContent` (`servo-paint`, `servo-paint-api`). Measured on the script thread of a Wikipedia article at rest: 37 % to 5.9 % of one core. Test: `animaciones`.
- **Fixed on 2026-12-23: animations that never ended.** An animating page gets its next frame when the previous one is painted, and a frame with no visible change was not painted. The animation then stopped and `finished`, `transitionend` or the next iteration never arrived. Upstream has this problem, and the change above made it more frequent. `handle_new_webrender_frame_ready` in `vendor/servo-paint/painter.rs` now also paints for animations, `needs_animation_ticks` in `servo-script` also counts the ones made with `animate()`, and `composited.rs` does not send a transform that is the same as before. Test: `animaciones`.
- **Fixed on 2026-12-23: a removed animation left its last value behind.** Taking away the class or the `animation` property cancelled the animation without computing the style again, so the element stayed half moved or half transparent. Upstream has this problem. Fixed in `update_animations_for_new_style` (`stylo`). Test: `animaciones`.
- Not measured: what `AudioWorklet` costs in long sessions.

### 14.3 Missing or incomplete functionality

- **Fixed on 2026-12-22: downloads by header, `download` attribute and `blob:`.** `vendor/servo-net/download.rs` sits between the network and the page: a successful navigation response that is an attachment, or that the engine cannot display, goes to the application as `NetToEmbedderMsg::Download`, and the page sees an empty 204. The same request is reused, the body is not kept in memory or in the cache, and closing the tab does not stop it. The `download` attribute counts only for the page's own origin, `blob:` and `data:`, as in other browsers. Without a user gesture, for a second file within 3 s, or for programs, the user is asked. Frames sandboxed without `allow-downloads` cannot download. Test: `descargas`.
- **Read:** downloads chosen from menus ("save page", "save link", the address field in the downloads page) still use a separate network client (`ureq`) with another user agent, and a program is recognised there only by its address, not by the name the server gives. No download can be paused or resumed.
- `subgrid` is not implemented. `scrollbar-width` is partly handled; `scrollbar-color` and `scrollbar-gutter` are not used by layout. The preference that enables these properties is on, so `CSS.supports()` may claim more than is drawn.
- **Added on 2026-12-22: protected content with PlayReady.** Pages use the standard API (Encrypted Media Extensions). `medios/src/claves.rs` talks to the Windows key system and `vendor/servo-script/dom/media/mediakey*.rs` implements the interfaces. Test: `protegido`, with Microsoft's public test server.
  - The engine never receives the decoded picture. Windows draws it with DirectComposition below the window (`medios/src/protegido.rs`); the page paints a marker colour there and `src/hueco.rs` makes those pixels transparent. The ANGLE patch recreates the window surface with transparency only when such a video exists.
  - Each origin has its own folder in the profile (`claves/`), so its own identifier. Clearing site data deletes it. Private windows use a temporary folder.
  - `encrypted-media` follows Permissions Policy: frames of another origin need `allow`.
  - Creating keys for the same folder from two threads fails at random inside Windows (`E_INVALIDARG`), so `Acceso::claves` takes turns. Measured with 24 requests at once: 5 of 15 browsers failed before, 0 of 30 after.
  - Limits: only temporary sessions, no PlayReady 3000 (hardware), no Widevine (needs an agreement with Google) and no ClearKey, which most WPT files of `encrypted-media` use. Translucent page elements above the video mix with black. In a frame, the video follows a scroll of the parent page up to 100 ms late. With no monitor connected or switched on, Windows refuses protected video (`0xC0262500`) but still plays protected sound. Many protected videos started in a few seconds make the graphics driver refuse more for a while (`0xC026251E`, seen with several browsers at once; one browser played 25 in a row).
  - **Unverified:** whether Spotify, Netflix or any other commercial service accepts RustNav, and the protected picture on a real screen, since Windows blanks it in captures. Whether distribution needs an agreement with Microsoft is also unknown.
- **Added on 2026-12-22: printing.** `window.print()` and Ctrl+P. The document is laid out again with the `print` medium and the width of the sheet, `vendor/servo-layout/printing.rs` decides where each sheet starts, and `vendor/servo-script/dom/window/printing.rs` keeps the page still until the end. `src/ventana/imprimir.rs` gives the surface the size of the paper and captures sheet by sheet; `src/impresora.rs` sends them to Windows from its own thread. Test: `imprimir`, with `RUSTNAV_IMPRIME` (only in `pruebas` builds) as the output folder or PDF.
  - A page can ask to print while the printer still finishes the previous job. The request waits in `Impresion::despues`; it used to be lost, and that page could never print again (fixed on 2026-12-23).
  - Limits: each sheet is an image of up to 300 dpi, so PDF text cannot be selected. No preview, `@page`, `orphans` or `widows`. Boxes are never moved to avoid a cut, so a sheet can end early, and then what is fixed at the bottom is not printed on it.
- **Added on 2026-12-23: AudioWorklet.** Each `AudioContext` runs its processors on its own thread, with its own JavaScript runtime. Test: `procesadores`. Limits: no `OfflineAudioContext.suspend()`, `AudioWorklet.port` or `renderSizeHint`; messages cannot carry `WebAssembly.Module` or `SharedArrayBuffer`; microtasks run after each processor.
- **Added on 2026-12-23: MediaRecorder and `canvas.captureStream()`.** `medios/src/grabador.rs` encodes with Windows, on its own thread. Test: `grabacion`. Limits: only MP4 (H.264 and AAC), only canvas and Web Audio sources, no camera, microphone, `HTMLMediaElement.captureStream()` or `srcObject` preview of a canvas. A recording delivered in slices has infinite `duration` and cannot be seeked until it has been played to the end.
- **Added on 2026-12-23: persistent `caches`.** `vendor/servo-storage/cache_storage.rs` keeps one SQLite file per cache inside the storage of the origin. It counts towards the quota, and clearing site data deletes it together with IndexedDB, which was not deleted before. Tests: `almacen`, and `cargo test --release -p servo-storage --lib`. Limits: a cache that is still in use after `caches.delete()` rejects its operations instead of working until released, and opaque responses are stored without their body.
- **Fixed on 2026-12-23: databases from earlier runs.** `indexedDB.databases()` and `deleteDatabase()` only saw what had been opened since the browser started, so they did nothing on the next visit. Test: `almacen` closes and reopens the browser.
- **Fixed on 2026-12-23: a page could crash through `history.state`.** Only the JavaScript bytes were kept, so going back to a state with images, files or rectangles brought the page down. Upstream Servo 0.9.0 has both problems. Test: `historial`.
- **Service workers: studied on 2026-12-23 and left out.** The engine has a skeleton without activation, `FetchEvent` or interception, and the preference stays off. Sites have to work without them, because browsers can refuse them. They would need the whole life cycle, a second path for every request (including media ranges and downloads) and a script and a thread for each site. Decide on isolation (item 10) first, because it changes where they would run.
- Not implemented: Widevine, extensions, password manager, service workers, WebRTC, camera and microphone, Navigation API. Shared memory and WebAssembly modules cannot be sent with `postMessage`. The engine contains a geolocation interface, but it is disabled and has no Windows provider.
- **Added on 2026-12-22: filter lists.** `src/bloqueador.rs` applies EasyList, EasyPrivacy and the Spanish list with the `adblock` crate. They are downloaded from easylist.to every 4 days and kept in the profile. The 58 fixed domains remain only for when no list is available. Measured: 42 ms to load, 5 MB, 2.9 µs per request. Rules that hide page elements are not applied, so gaps remain. Test: `filtros`.

### 14.4 Maintainability

- The size of the Servo changes is the main limit on future updates. `vendor/PARCHES.md` gives the first purpose of each file, but not its test or whether upstream already has an equivalent.
- **Fixed on 2026-12-22:** `src/compat.js` did not run in frames of the same origin, because their page reuses the window created for the initial empty document. It does not run in that empty document itself (about 5 ms each), only in what is written or loaded into it. Test: `marcos`.
- `src/compat.js` covers part of the SVG DOM, locks, ScriptProcessor, fonts and other APIs from page scripts. It is slower and less faithful than the engine, and pages can observe it. Move it to Rust gradually, by measured use.
- `src/ventana.rs` (2,052 lines) mixes input, tabs, engine notices and drawing. `ejecutar` and `aviso` are its longest functions. Split it only when changing those parts.

### 14.5 Isolation study (2026-12-23)

The Cargo feature `procesos` builds a prototype with one process per site. It is off by default and must never be packaged. Run it with `RUSTNAV_PROCESOS=1`; `RUSTNAV_NIVEL=baja` or `minimo` also lowers the integrity level of the page processes.

**Measured, without lowering permissions:**

- It works on Windows: 160 of 160 sampled WPT files give the same result as with one process.
- 22 of the 26 browser tests pass completely. Three show what depends on a single process: `permisos` (features granted with `allow` to a frame of another origin are lost), `memoria_compartida` (the browser does not close cleanly) and one case of `procesadores` (the page waits 0.3 to 0.4 s for the sound thread). In `protegido`, sound works. **Unverified:** protected video, which was tried only without a monitor. By reading, it cannot work, because it is placed through a global shared with the window.
- Mouse capture (`puntero`) also uses shared global state and has no test. `cifrado` is only used in the main process.
- Private memory with four sites: 778 MB instead of 709 MB. A small page costs about 18 MB.
- If the browser is killed, its page processes stay alive. They need a job object.

**Measured, with low integrity:** the page crashes on the first message that carries a channel (`Acceso denegado`). To send a channel, shared memory or a large message, `ipc-channel` 0.23.2 opens the receiving process with `PROCESS_DUP_HANDLE`. A page process therefore needs that permission over the browser, and whoever has it can take full control of the browser. **No sandbox is worth anything until this changes**, and separate processes without it add memory and little security.

**Plan, in this order. Each step must keep the tests passing:**

1. Patch `ipc-channel` so that the browser process always copies the handles, both to and from the pages, and so that two page processes never open each other.
2. Move the state shared through globals to messages: position of protected video, mouse capture and inherited permissions.
3. Start the page processes inside a job object, with mitigation policies, a restricted token and low integrity, and then AppContainer. Fonts, decoders, sound and the PlayReady folder need a decision each.
4. Only then turn it on, first as an option.

## 15. Prioritized Improvements

Items 1 to 4 (local files, idle callbacks, interface redraw, downloads), 6 (permissions) and 7 (patch inventory) are done. The numbering is kept.

| # | Improvement | Impact | Regression risk | Proof required |
|---|---|---|---|---|
| 5 | CI for the browser itself: building Servo and running the browser tests (the vulnerability check is done) | High | None | A change that breaks a test is reported without running anything by hand |
| 8 | Grid, flex, sizing and overflow failures | High | Medium to high | WPT folders, no regression in the full run |
| 9 | Move `compat.js` to the engine | Medium | Medium | WPT of each API before removing its polyfill |
| 10 | Process isolation on Windows: steps in 14.5 (the study is done) | Very high | Very high | All browser tests and the full WPT run with one process per site, and a page process that cannot open the browser |

## 16. Roadmap

1. **Safety and closure:** done on 2026-12-22.
2. **Trustworthy base:** the WPT baseline, the patch inventory and the licence file are done. The workflow that builds and tests the browser (item 5) is written but has never run.
3. **Everyday use:** done on 2026-12-22 (printing and filter lists).
4. **Compatibility:** item 8 folder by folder, then `html/*` and `cssom*`, then `subgrid` and scrollbars. Item 9 alongside.
5. **Web applications and media:** done on 2026-12-23, except service workers (14.3).
6. **Isolation:** the study is done (14.5). The work itself is item 10. Avoid adding new global state shared by engine and application.

Widevine requires an agreement with Google and is outside the plan; PlayReady is done (14.3). Full Chromium or Firefox compatibility is not a promise.

## 17. Working Commands

- Quick check: `cargo check --release --features pruebas`
- Tests: `cargo test --release --features pruebas`. The `pruebas` feature must never be in a packaged build. `pantalla` fails if another program keeps the screen on.
- Package: `powershell -NoProfile -ExecutionPolicy Bypass -File empaquetar.ps1`. Close RustNav first.
- WPT: `pruebas/wpt/corre.py EXE LIST OUTPUT [N]`, then `compara.py BEFORE AFTER`. Two runs at once need different ports (`WPT_PUERTO`, 8127 by default) and disturb each other, so never do it for a complete run. Repeat the files that get worse, since several depend on timing. `faltan.py OUTPUT [FILTER]` lists what passes in Firefox and Chrome but not here. After a verified improvement, replace `base.jsonl.gz`.
- Published flaws of the dependencies: `python pruebas/avisos.py`. Note a reviewed flaw in `REVISADOS` with its reason.
- Storage engine: `cargo test --release -p servo-storage --lib`. It leaves a `bottles` folder in `vendor/servo-storage`, which git ignores.
- Isolation prototype (14.5): `cargo build --release --features pruebas,procesos`. Never package it.
- Patch inventory: `python pruebas/parches.py` after any change in `vendor/`.
- Rendering drops to 30 fps after 10 s without input by design. Performance pages must be shorter than that.

## 18. Long-Term Goal

The long-term goal is to make RustNav a robust, standards-compliant and efficient browser for daily use, streaming and gaming, while continuously improving Servo's capabilities and preserving the project's technical integrity.
