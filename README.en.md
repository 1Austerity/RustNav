# RustNav

[Leer en español](README.md)

A lightweight web browser for Windows, written in Rust. It uses the [Servo](https://servo.org) engine, not Chromium.

## Features

- Its own single-line interface: the active tab opens up and holds its address and buttons, so the rest of the window is left for the page.
- One field (Ctrl+L) to go to an address, search, jump to an open tab or run a command such as settings, print or private window. Commands are typed in Spanish.
- Tabs on top or on the side, with pinning and a tab search. Closed tabs can be reopened.
- Bookmarks, history, downloads, find in page and private windows.
- Tracker and ad blocking with the EasyList filter lists, which you choose in Settings and which update by themselves.
- Video and sound with nothing extra to install: YouTube, Shorts, TikTok, Twitch, Dailymotion and Vimeo.
- Browser games, 2D and 3D, with keyboard, mouse or an Xbox-style gamepad.
- Light and dark themes, with your choice of colors and backgrounds.
- If a page crashes, it reloads by itself and the other tabs keep working.

## What's new in this version

- New design. The new tab page brings together the field, your bookmarks, the sites you visit most and your latest pages, under an invented nautical chart that changes every day. You can start typing there without clicking first.
- Many more browser games work: sound, 3D graphics, saved games, mouse capture and gamepads.
- Games on game portals can go full screen, if the portal allows it.
- Games run at a steady 60 frames per second, if your computer can keep up.
- Pages that sometimes stayed black or half-loaded on the first visit now load fully.
- If a site only exists unencrypted (`http`), the browser warns you and lets you choose whether to continue.
- 2D canvases (`<canvas>`) draw like they do in other browsers: filters, shadows, gradients, patterns and text, including Arabic and Hebrew.
- Sites can prioritize their own work (`scheduler.postTask` and `scheduler.yield`), so they respond sooner while loading.
- CSS transitions and animations can be paused, moved, finished or canceled from the page (`getAnimations()`), and registered CSS variables can be animated too.
- In the official compatibility tests ([Web Platform Tests](https://web-platform-tests.org)), 1456 of the 2724 test files we run pass completely. Measured the way we did before, the number went up from 1164 to 1391.
- An ad or embedded page can no longer ask for permissions in the name of the site you're visiting, and what you allow counts only for that exact address. Sites can limit which features their frames use (`Permissions-Policy` and `allow`).
- Pages and games embedded in their own site now have the same features as the page that holds them.
- Downloads requested by the server, links with `download` and files created by the page itself now work. If you didn't ask for them with a click, or the file is a program, the browser asks first.
- A page whose address ends in `.pdf` or `.zip` but isn't a file opens instead of being downloaded.
- Sites can no longer load images, scripts or pages stored on your computer or your Windows network.
- The new tab page no longer uses the processor while you're not doing anything.
- Pages can be printed or saved as PDF (Ctrl+P), with the styles each site prepares for paper. Backgrounds and the text in the margins are chosen in Settings, Impresión.
- Blocking uses full filter lists instead of 58 fixed addresses. They're downloaded from easylist.to every four days.
- Sites can play sound and video protected with PlayReady, the Microsoft system that comes with Windows. See the [limitations](#limitations): a site using it doesn't mean it accepts RustNav.
- Sites can generate or change sound on its own thread (`AudioWorklet`), without cuts even if the page is busy.
- Sites can record what's drawn on a canvas and the sound they generate as MP4 (`MediaRecorder`).
- What a site stores to load faster (`caches`) is still there when you reopen the browser, and is deleted with the site data.
- Pages are laid out more like in other browsers: proportions (`aspect-ratio`), SVG drawings without sizes, table cells, `position: sticky`, subscripts and right-to-left text. `@scope` and `@starting-style` also work, and `transform` and `opacity` animations use much less CPU.
- Animations always finish, even when the change cannot be seen, and an element goes back to its place when its animation is removed instead of staying halfway.
- Writing on sites works as in other browsers: undo and redo (Ctrl+Z and Ctrl+Y), moving the cursor and selecting by words, lines and paragraphs, also in mail and document editors. Text from the emoji panel and from keyboards of other languages is no longer lost.
- New option, experimental and off by default: isolate each site in its own process, with no access to your files (Settings, Privacy).
- Work that sites leave for idle time (`requestIdleCallback`) now really waits for it, and registering a CSS variable updates what's already on screen.

## Using it

The repository doesn't include a compiled program: you need to [build it](#building-it) first. Then open `RustNav\RustNav.exe`. The two `.dll` files in that folder must stay next to the program.

| Shortcut | Action |
|---|---|
| Ctrl+T / Ctrl+W | Open / close tab |
| Ctrl+Shift+T | Reopen the last closed tab |
| Ctrl+Shift+A | Search your tabs |
| Ctrl+L | Go to an address, search or run a command |
| Ctrl+Shift+N | Private window |
| Ctrl+D | Bookmark this page |
| Ctrl+F | Find in page |
| Ctrl+P | Print |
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
- `tests\campo.rs` uses the address field the way a person would: it switches tabs, opens the settings, backs out with Esc and types in the new tab page.
- `tests\editores.rs` types with real keys in fields and editable areas: moving the cursor, deleting, cutting, pasting and undoing.
- `tests\aislado.rs` checks that each isolated site runs confined in its own process, and that one crashing doesn't take the others down. `tests\juego.rs` checks mouse capture.
- `tests\descargas.rs` checks each kind of download, the ones that need permission and the ones that must not start.
- `tests\permisos.rs` checks what each frame can use, and `tests\marcos.rs` that what the browser adds also works inside frames.
- `tests\imprimir.rs` checks what comes out on paper: where each sheet is cut, the print styles, frames, and that the page doesn't notice anything else.
- `tests\filtros.rs` checks that the list rules apply according to who requests each file and what type it is.
- `tests\protegido.rs` checks protected content: what pages are granted, and that an encrypted sound and an encrypted video play to the end with a license. It uses Microsoft's public test server; without a connection, that part is skipped and says so.
- `tests\estilos.rs` checks that styles stay up to date when the page changes (`:has()`, `@scope`, `@starting-style`, imported sheets); `tests\medidas.rs`, the size and position of each box; and `tests\historial.rs`, what happens when going back and forward.
- `tests\procesadores.rs` checks sound made by the page on its own thread; `tests\grabacion.rs`, that recordings look and sound like the original; and `tests\almacen.rs`, that what's stored in `caches` is found and is still there on another visit.
- `python pruebas\avisos.py` looks for published security flaws in the libraries RustNav uses. `.github\workflows` repeats it on GitHub every Monday and with every change, and also builds the browser and runs all these tests.
- `pruebas\wpt` runs official [Web Platform Tests](https://web-platform-tests.org) in RustNav, compares two versions and lists what fails here but not in Firefox or Chrome. `base.jsonl.gz` is the latest full result.
- `pruebas\minimos` has short compatibility cases, one per feature.

## Changes to third-party libraries

`vendor\` holds twenty-six libraries with changes; `vendor\PARCHES.md` lists them file by file, with the reason, and is rebuilt with `python pruebas\parches.py`. In the code they're marked "Cambio local de Oxido" (Óxido was the browser's previous name):

- `servo`: tells the window about downloads and what is to be printed (`webview_delegate.rs`).
- `mozangle`: presents the image with DirectX "flip" mode. Without it, the window shows up blank on some computers. With protected video, the window also becomes transparent where that video goes, because Windows draws it underneath.
- `servo-wakelock`: on Windows it really keeps the screen on; the original did nothing. It's requested by videos being watched (not music or silent decorations) and by `navigator.wakeLock`, and released when the page is hidden, closed or crashes.
- `servo-script` and `servo-script-bindings`: add what sites use and was missing: video in chunks (`MediaSource`), animations from JavaScript (CSS ones too, with `getAnimations()`), sound on its own thread (`AudioWorklet`), recording (`MediaRecorder`), `caches`, `requestIdleCallback`, prioritized tasks (`scheduler`), `document.all`, smooth and snapped scrolling (`scroll-snap`), dialogs, named frames across different sites, load timing, mouse capture, gamepads and full screen from frames of another site (`dom/document/fullscreen_frames.rs`), images and frames that wait until they're near the screen (`loading=lazy`), telling the page when it's no longer visible (`visibilitychange`), the clipboard, copy only and only after a click, and protected content (Encrypted Media Extensions, `dom/media/mediakey*.rs`). They fix drop-down lists, form fields and WebGL, and prepare SVGs with the page's styles (`dom/svg/serializador.rs`). WebAssembly shared memory no longer crashes the page: only the needed part is copied (`buffer_source.rs`).
- `servo-embedder-traits`, `servo-constellation-traits` and `servo-script-traits`: the messages for printing. `servo-layout\printing.rs` splits the page into sheets, and `servo-script\dom\window\printing.rs` handles what the page does meanwhile.
- `servo-constellation`: when you go to another address, it cancels the one still loading. If a page crashes, it reloads by itself and doesn't take the others down.
- `servo-layout` and `servo-layout-api`: styles inside `<svg>`, masks and clipping, columns, lists and counters, ellipsis, `contain`, `:has()`, flex sizes, tables and text fields. A layout failure no longer leaves the page blank.
- `stylo` and `stylo_atoms`: `@container`, `@counter-style`, `scroll-snap`, `scroll-padding`, `scroll-margin` and other CSS properties, and control of CSS animations from the page.
- `servo-fonts`: breaks long words and recognizes the names and metrics of Windows fonts.
- `servo-canvas` and `servo-canvas-traits`: shadows, filters (`filter`), conic gradients, patterns, smoothed images and font weight in 2D canvases.
- `servo-webgl`: 3D textures and other WebGL 2 features.
- `servo-media-audio`: a sound compressor, and a silent block no longer brings the audio down.
- `servo-net` and `servo-net-traits`: draw SVGs without flicker, animated ones too, and keep their proportions. A file requested twice while downloading no longer arrives empty the second time, and one cut off halfway is a network error and isn't cached (`http_loader.rs`).
- `servo-paint` and `servo-paint-api`: move what's animated with `transform` and `opacity` without redrawing the page.
- `servo-storage` and `servo-storage-traits`: keep `caches` on disk (`cache_storage.rs`) and indexes in page databases. Canceling one halfway through creation no longer locks it, and a unique index is checked when it's created.
- `ipc-channel`: hands out access to memory and channels from the browser, and starts the page processes confined when sites are isolated.
- `servo-default-resources`: error pages in Spanish.

When updating Servo, these changes have to be reapplied or removed from `[patch.crates-io]` in `Cargo.toml`.

Also, `src\compat.js` adds to every page some JavaScript functions the engine doesn't have, and `medios\` plays video and sound with the Windows decoders (nothing to install), including PlayReady-protected ones. `cifrado\` remembers the unencrypted sites you've accepted until you close the browser.

The browser identifies itself to sites as Firefox. With its own name or Servo's, some sites refuse entry (Canva and WhatsApp, for example).

## Limitations

- For protected content (DRM) it only supports PlayReady. Widevine, the Google system almost every site uses outside Edge, needs an agreement with Google. Netflix, Spotify and other services haven't been verified to work: each one decides which browsers it accepts, and Netflix doesn't list this one.
- Screenshots show protected video in black (Windows does that). Licenses aren't stored for offline viewing.
- Ad blocking stops ads from loading, but doesn't remove the gap they leave on the page.
- Downloads can't be paused, or resumed if they're cut off.
- What's printed is a picture of each sheet: text can't be selected in a PDF. There's no preview, and margins set by the site (`@page`) are ignored.
- Sites don't work offline, because there are no service workers, and they can't use the camera or microphone. Recordings come out as MP4, not WebM.
- It has no extensions, password manager or geolocation.
- Some complex sites look or work worse than in Chrome or Firefox, or use more CPU. The engine is still missing, among other things, `subgrid`, vertical text, hyphenation, scrollbar styling and WebGL in the background.
- Some games don't work yet or haven't been tested. The heaviest ones can take several GB of memory.
- Some sites ask you to prove you're not a robot more often than with a well-known browser.
- By default, pages aren't isolated in a sandbox. The option "Aislar los sitios (en pruebas)" takes away their access to your files, but it doesn't fully protect one site from another yet, doesn't play protected video and doesn't use fonts installed only for your user. For banking and sensitive accounts, use a browser with full isolation.
- Editors on sites paste only the text, without formatting or images.

## License

[Mozilla Public License 2.0](LICENSE). The libraries in `vendor\` keep their own.
