# RustNav

[Leer en español](README.md)

A lightweight web browser for Windows, written in Rust. It uses the [Servo](https://servo.org) engine, not Chromium.

## Features

- Tabs on top or on the side, with pinning and a tab search. Closed tabs can be reopened.
- Bookmarks, history, downloads, find in page and private windows.
- Tracker and ad blocking.
- Video and sound with nothing extra to install: YouTube, Shorts, TikTok, Twitch, Dailymotion and Vimeo.
- Browser games, 2D and 3D, with keyboard, mouse or an Xbox-style gamepad.
- Light and dark themes, with your choice of colors and backgrounds.
- If a page crashes, it reloads by itself and the other tabs keep working.

## What's new in this version

- Many more browser games work: sound, 3D graphics, saved games, mouse capture and gamepads.
- Games on game portals can go full screen, if the portal allows it.
- Games run at a steady 60 frames per second, if your computer can keep up.
- Pages that sometimes stayed black or half-loaded on the first visit now load fully.
- If a site only exists unencrypted (`http`), the browser warns you and lets you choose whether to continue.
- 2D canvases (`<canvas>`) draw like they do in other browsers: filters, shadows, gradients, patterns and text, including Arabic and Hebrew.
- Sites can prioritize their own work (`scheduler.postTask` and `scheduler.yield`), so they respond sooner while loading.
- CSS transitions and animations can be paused, moved, finished or canceled from the page (`getAnimations()`), and registered CSS variables can be animated too.
- In the official compatibility tests ([Web Platform Tests](https://web-platform-tests.org)), the number of test files that pass completely went up from 1164 to 1294 out of the 2724 we run.
- Sites can no longer load images, scripts or pages stored on your computer or your Windows network.
- The new tab page no longer uses the processor while you're not doing anything.
- Work that sites leave for idle time (`requestIdleCallback`) now really waits for it, and registering a CSS variable updates what's already on screen.

## Using it

The repository doesn't include a compiled program: you need to [build it](#building-it) first. Then open `RustNav\RustNav.exe`. The two `.dll` files in that folder must stay next to the program.

| Shortcut | Action |
|---|---|
| Ctrl+T / Ctrl+W | Open / close tab |
| Ctrl+Shift+T | Reopen the last closed tab |
| Ctrl+Shift+A | Search your tabs |
| Ctrl+L | Go to the address bar |
| Ctrl+Shift+N | Private window |
| Ctrl+D | Bookmark this page |
| Ctrl+F | Find in page |
| Ctrl+H / Ctrl+J | History / downloads |
| Ctrl+, | Settings |
| F11 | Full screen |

Tabs can go on top or on the side, and you pin them with a right click. Color, theme and background are chosen in Settings, Appearance.

The interface is in Spanish.

Your data is stored in `%APPDATA%\RustNav`. If the folder with the old name (`NavegadorOxido`) exists, it's renamed when the browser opens.

## Memory and CPU

- Each tab keeps 3 pages alive backward and 3 forward. The rest reload when you go back to them.
- Tabs you don't look at for 5 minutes free their memory and reload when you return. You can change the time in Settings, Performance.
- Animations run at 60 frames per second, and at 30 if you don't touch anything for 10 seconds or use another window. In full screen they don't slow down for inactivity. When minimized, the page isn't drawn.

## Building it

```powershell
.\empaquetar.ps1
```

You need Rust, Visual Studio Build Tools (C++), LLVM and Python 3. Copy `.cargo\config.ejemplo.toml` to `.cargo\config.toml` and set the paths for your computer.

## Tests

```powershell
cargo test --release --features pruebas
```

- `tests\fallos.rs` opens the real browser and makes its pages crash: the other tabs must stay alive.
- `tests\memoria_compartida.rs` passes WebAssembly shared memory, the kind games with threads use, to WebGL, `TextDecoder`, `fetch` and others: it must work or throw a `TypeError`, as the standard says.
- `tests\directo.rs` checks live videos, whose length is "infinite"; `tests\descargas_cortadas.rs` checks that a file that arrives half-downloaded is an error and isn't cached; and `tests\indices.rs` checks unique indexes in page databases.
- `tests\imagenes.rs` checks that images and frames with `loading=lazy` wait until they're near the screen and always end up loading, also inside another site; `tests\portapapeles.rs` checks that sites can only copy after a click and never read what was copied.
- `tests\pantalla.rs` asks Windows whether the screen stays on while a video plays or with `navigator.wakeLock`, and whether it stops when paused, when it ends, when switching tabs or when the frame is removed. While it runs, no other program can be playing a video.
- `tests\encaje.rs` checks that carousels and pages with `scroll-snap` end up snapped when scrolled by code or with the mouse wheel, stay snapped when sizes change, and that `scroll-padding` and `scroll-margin` leave the space they ask for.
- `tests\lienzo.rs` checks filters, patterns, gradients, strokes, pixel reading and text in the 2D canvas, including Arabic and Hebrew.
- `tests\tareas.rs` checks prioritized tasks (`scheduler.postTask` and `scheduler.yield`): order, delays, cancellations and what's inherited, in the page, across frames and in the background.
- `tests\animaciones.rs` checks CSS transitions and animations controlled from the page (`getAnimations()`: pausing, moving, finishing and canceling them), their events and animated CSS variables.
- `tests\archivos_locales.rs` checks that a site can't open anything on your computer, and that pages saved on disk can still use the files next to them; `tests\reposo.rs`, that the new tab page doesn't use the processor.
- `pruebas\wpt` runs official [Web Platform Tests](https://web-platform-tests.org) in RustNav, compares two versions and lists what fails here but not in Firefox or Chrome. `base.jsonl.gz` is the latest full result.
- `pruebas\minimos` has short compatibility cases, one per feature.

## Changes to third-party libraries

`vendor\` holds nineteen libraries with changes; `vendor\PARCHES.md` lists them file by file and is rebuilt with `python pruebas\parches.py`. In the code they're marked "Cambio local de Oxido" (Óxido was the browser's previous name):

- `mozangle`: presents the image with DirectX "flip" mode. Without it, the window shows up blank on some computers.
- `servo-wakelock`: on Windows it really keeps the screen on; the original did nothing. It's requested by videos being watched (not music or silent decorations) and by `navigator.wakeLock`, and released when the page is hidden, closed or crashes.
- `servo-script` and `servo-script-bindings`: add what sites use and was missing: video in chunks (`MediaSource`), animations from JavaScript (CSS ones too, with `getAnimations()`), `requestIdleCallback`, prioritized tasks (`scheduler`), `document.all`, smooth and snapped scrolling (`scroll-snap`), dialogs, named frames across different sites, load timing, mouse capture, gamepads and full screen from frames of another site (`dom/document/fullscreen_frames.rs`), images and frames that wait until they're near the screen (`loading=lazy`), telling the page when it's no longer visible (`visibilitychange`), and the clipboard, copy only and only after a click. They fix drop-down lists, form fields and WebGL, and prepare SVGs with the page's styles (`dom/svg/serializador.rs`). WebAssembly shared memory no longer crashes the page: only the needed part is copied (`buffer_source.rs`).
- `servo-constellation`: when you go to another address, it cancels the one still loading. If a page crashes, it reloads by itself and doesn't take the others down.
- `servo-layout` and `servo-layout-api`: styles inside `<svg>`, masks and clipping, columns, lists and counters, ellipsis, `contain`, `:has()`, flex sizes, tables and text fields. A layout failure no longer leaves the page blank.
- `stylo` and `stylo_atoms`: `@container`, `@counter-style`, `scroll-snap`, `scroll-padding`, `scroll-margin` and other CSS properties, and control of CSS animations from the page.
- `servo-fonts`: breaks long words and recognizes the names and metrics of Windows fonts.
- `servo-canvas` and `servo-canvas-traits`: shadows, filters (`filter`), conic gradients, patterns, smoothed images and font weight in 2D canvases.
- `servo-webgl`: 3D textures and other WebGL 2 features.
- `servo-media-audio`: a sound compressor, and a silent block no longer brings the audio down.
- `servo-net` and `servo-net-traits`: draw SVGs without flicker, animated ones too, and keep their proportions. A file requested twice while downloading no longer arrives empty the second time, and one cut off halfway is a network error and isn't cached (`http_loader.rs`).
- `servo-storage` and `servo-storage-traits`: indexes in page databases. Canceling one halfway through creation no longer locks it, and a unique index is checked when it's created.
- `servo-default-resources`: error pages in Spanish.

When updating Servo, these changes have to be reapplied or removed from `[patch.crates-io]` in `Cargo.toml`.

Also, `src\compat.js` adds to every page some JavaScript functions the engine doesn't have, and `medios\` plays video and sound with the Windows decoders (nothing to install). `puntero\` captures the mouse for games, and `cifrado\` remembers the unencrypted sites you've accepted until you close the browser.

The browser identifies itself to sites as Firefox. With its own name or Servo's, some sites refuse entry (Canva and WhatsApp, for example).

## Limitations

- It doesn't play DRM-protected content: Netflix, Spotify and some Vimeo videos.
- It only downloads links that end in a known extension (`.zip`, `.pdf`…). Downloads requested by the server, links with `download` and files created by the page itself don't work yet.
- It has no extensions, printing, password manager or geolocation.
- Some complex sites look or work worse than in Chrome or Firefox, or use more CPU. The engine is still missing, among other things, `subgrid`, vertical text, hyphenation, scrollbar styling and WebGL in the background.
- Some games don't work yet or haven't been tested. The heaviest ones can take several GB of memory.
- Some sites ask you to prove you're not a robot more often than with a well-known browser.
- On Windows, Servo doesn't isolate pages in a sandbox. For banking and sensitive accounts, use a browser that does.

## License

[Mozilla Public License 2.0](LICENSE). The libraries in `vendor\` keep their own.
