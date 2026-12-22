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
- Windows multimedia integration through the `medios/` directory and native decoders.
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

The last complete WPT run has 1294 fully passing test files out of 2724 tested files (see section 13 for its scope and limits). Verify the current baseline before using it for comparisons.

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

- No DRM support for protected media.
- No browser extension system.
- No printing support.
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

## 13. Verified Project Status (audit of 2026-12-22)

### Size and structure

- Own code: about 14,900 lines. `src/` holds the application, `medios/` Windows media, sound and gamepads, `puntero/` mouse capture, `cifrado/` HTTP exceptions, `src/compat.js` 1,221 lines of injected polyfills.
- `vendor/`: **19** patched crates. About 290 files differ from upstream, roughly +23,700 / -3,500 lines. `vendor/PARCHES.md` lists them file by file and is generated by `python pruebas/parches.py`; 69 files carry no explanation, many of which only declare a module. The largest are `servo-script` (143 files, +13,100), `servo-layout` (35, +5,300), `servo-canvas` (8, +1,000), `servo-script-bindings` (44, +980), `stylo` (14, +900).
- Local changes carry the marker `Cambio local de Oxido` (the browser's former name), except in `servo-default-resources` and `stylo_atoms`, which have none.
- Everything runs in **one process**: interface, network, page scripts, layout and decoders.
- `puntero` and `cifrado` share global state between engine and application. This works only because there is a single process.

### Tests that exist

- Unit tests: 23 in `src/`, 11 in `medios/`, 1 in `puntero/`, 3 in `cifrado/`, 7 in the patched `servo-canvas`, 2 in the patched `servo-net`.
- 14 browser tests in `tests/`: animaciones, archivos_locales, descargas_cortadas, directo, encaje, fallos, imagenes, indices, lienzo, memoria_compartida, pantalla, portapapeles, reposo, tareas.
- `servo-layout` and `servo-script`, the two most modified crates, have no unit tests for the local changes. They depend on the browser tests and WPT.
- No continuous integration and no dependency vulnerability check (966 locked packages; `cargo-audit` and `cargo-deny` are not installed).

### WPT baseline

- Last complete run (2026-12-22, current tree): **1294 of 2724 files fully passing**, 102,073 subtests, no crashes. The previous one had 1274 and 100,564. The 24 files that got worse were run again and gave the same totals in both versions, so they were timing, except `custom-property-animation-transform-none.tentative`, which used to pass one case by accident and fails in Firefox too.
- 2583 of those files pass in both Firefox and Chrome. 226 of them need WebDriver automation, which the harness lacks. Of the other 2357, 1072 still fail in RustNav: these are the real gaps the harness can measure.
- Largest groups of such failures: `html/browsers`, `css/css-grid`, `html/rendering`, `html/semantics`, `html/interaction`, `css/css-flexbox`, `css/cssom-view`, `html/dom`, `css/cssom`, `css/css-sizing`, `css/css-overflow`.
- `pruebas/wpt/` holds everything needed to repeat it: `lista.txt` (the 2724 files), `base.jsonl.gz` (the last complete result), `interoperables.txt` (files that pass in both Firefox and Chrome) and `faltan.py` (what is missing). `lista-extra.txt` has 335 files outside the measured set. The tests come from `wpt.live`, which changes over time.

### Measurements (one computer, one sample unless noted)

| Page | Private memory | CPU at rest, share of one core |
|---|---|---|
| New tab | 142-152 MB | 0 % (was 11-15 % before the fix in 14.2) |
| Empty local page | 194 MB | 0 % |
| example.com | 216 MB | 0-0.3 % |
| Wikipedia article | 322-326 MB | 19-20 % after 5 s, 9-13 % after 25-31 s, mostly the interface thread and the page script; cause unknown |
| GitHub repository | 505 MB | 0 % |

The window appears in 0.3 to 0.5 s. The executable is 148 MB.

### Closed on 2026-12-22

`requestIdleCallback` timing, the restyle after `CSS.registerProperty()`, local files refused to web pages (14.1) and interface redraw only when due (14.2). All 14 browser tests, the unit tests, the regression pages and the complete WPT run were checked, and the build was packaged and verified.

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
2. **High, read: no content sandbox and a single process.** A memory error in the engine or a decoder exposes everything the user can access. Servo's `multiprocess` feature can start child processes on Windows, but without isolation, and `gaol` does not support Windows.
3. **High, read: permissions are not separated by requester.** `Document::allowed_to_use_feature` always returns true for active documents because Permissions Policy is not implemented. The prompt names the site of the tab, not the frame that asks, and saved decisions use the host without scheme or port.
4. **Fixed with item 1:** a pop-up still at `about:blank` could be taken to a local file. It was exploitable, and the same test covers it.
5. **Medium:** no update mechanism, code signing, certificate revocation check or malicious-site list.
6. **Low, read:** with developer tools enabled (off by default), any local program can connect to port 7000.

### 14.2 Performance

- **Fixed on 2026-12-22:** the new tab repainted continuously, because `has_requested_repaint()` in egui 0.34 is also true for *delayed* requests. The interface now separates immediate requests from delayed ones. Measured: 12.8 % to 0 % of one core. Test: `reposo`.
- **Open:** a Wikipedia article keeps using about 10 % of one core at rest. The cause has not been investigated.

### 14.3 Missing or incomplete functionality

- **Verified: three common kinds of download do nothing useful:** responses with `Content-Disposition: attachment`, links with the `download` attribute, and `blob:` URLs. Only addresses ending in a known extension are downloaded.
- **Read:** downloads use a separate network client (`ureq`) with another user agent, and cannot resume. A disk write error leaves the `.parte` file behind.
- `subgrid` is not implemented. `scrollbar-width` is partly handled; `scrollbar-color` and `scrollbar-gutter` are not used by layout. The preference that enables these properties is on, so `CSS.supports()` may claim more than is drawn.
- Not implemented: DRM, extensions, printing, password manager, service workers, AudioWorklet, MediaRecorder, WebRTC, `@starting-style`, Navigation API. The engine contains a geolocation interface, but it is disabled and has no Windows provider.
- Tracker blocking is a fixed list of 58 domains, without filter lists.

### 14.4 Maintainability

- The size of the Servo changes is the main limit on future updates. `vendor/PARCHES.md` gives the first purpose of each file, but not its test or whether upstream already has an equivalent.
- `src/compat.js` covers part of the SVG DOM, locks, ScriptProcessor, fonts and other APIs from page scripts. It is slower and less faithful than the engine, and pages can observe it. Move it to Rust gradually, by measured use.
- `src/ventana.rs` (1,913 lines) mixes input, tabs, engine notices and drawing. `ejecutar` has about 250 lines and `aviso` about 195. Split it only when changing those parts.

## 15. Prioritized Improvements

Items 1 to 3 (local files, idle callbacks, interface redraw) are done. The numbering is kept.

| # | Improvement | Impact | Regression risk | Proof required |
|---|---|---|---|---|
| 4 | Downloads by header, `download` attribute and `blob:` | High | Medium | Browser tests for each kind and for blocked automatic downloads |
| 5 | CI and dependency vulnerability check (the WPT list and baseline are already in the repository) | High | None | A change that breaks a test is reported without running anything by hand |
| 6 | Permissions Policy and permissions by origin | High | Medium | WPT `permissions-policy`, cross-origin frame test |
| 7 | Explain the files marked in `vendor/PARCHES.md` and note upstream equivalents | Medium | None | The inventory reports no unexplained files |
| 8 | Grid, flex, sizing and overflow failures | High | Medium to high | WPT folders, no regression in the full run |
| 9 | Move `compat.js` to the engine | Medium | Medium | WPT of each API before removing its polyfill |
| 10 | Process isolation on Windows | Very high | Very high | Prototype and measurements before any commitment |

## 16. Roadmap

1. **Safety and closure:** done on 2026-12-22.
2. **Trustworthy base:** the WPT baseline, the patch inventory and the licence file are done. The rest of items 5 and 7 remains.
3. **Everyday use:** items 4 and 6, then printing and filter lists.
4. **Compatibility:** item 8 folder by folder, then `html/*` and `cssom*`, then `subgrid` and scrollbars. Item 9 alongside.
5. **Web applications and media:** service workers, AudioWorklet, MediaRecorder; investigate the CPU used by idle pages.
6. **Isolation:** item 10. First study `multiprocess` on Windows with AppContainer or restricted tokens and job objects. `puntero`, `cifrado` and shared WebAssembly memory need a design that works between processes, so avoid adding new global state shared by engine and application.

DRM requires agreements with third parties and is outside the plan. Full Chromium or Firefox compatibility is not a promise.

## 17. Working Commands

- Quick check: `cargo check --release --features pruebas`
- Tests: `cargo test --release --features pruebas`. The `pruebas` feature must never be in a packaged build. `pantalla` fails if another program keeps the screen on.
- Package: `powershell -NoProfile -ExecutionPolicy Bypass -File empaquetar.ps1`. Close RustNav first.
- WPT: `pruebas/wpt/corre.py EXE LIST OUTPUT [N]`, then `compara.py BEFORE AFTER`. Never run two at once (port 8127). Repeat the files that get worse, since several depend on timing. `faltan.py OUTPUT [FILTER]` lists what passes in Firefox and Chrome but not here. After a verified improvement, replace `base.jsonl.gz`.
- Patch inventory: `python pruebas/parches.py` after any change in `vendor/`.
- Rendering drops to 30 fps after 10 s without input by design. Performance pages must be shorter than that.

## 18. Long-Term Goal

The long-term goal is to make RustNav a robust, standards-compliant and efficient browser for daily use, streaming and gaming, while continuously improving Servo's capabilities and preserving the project's technical integrity.
