# RustNav

[Read in English](README.en.md)

Navegador web ligero para Windows, escrito en Rust. Usa el motor [Servo](https://servo.org), no Chromium.

## Qué tiene

- Una interfaz propia en una sola línea: la pestaña activa se abre y lleva dentro su dirección y sus botones, y el resto de la ventana queda para la página.
- Un solo campo (Ctrl+L) para ir a una dirección, buscar, saltar a una pestaña abierta o dar órdenes como «ajustes», «imprimir» o «ventana privada».
- Pestañas arriba o en el lateral, fijadas y con buscador. Las cerradas se pueden reabrir.
- Marcadores, historial, descargas, búsqueda en la página y ventanas privadas.
- Bloqueo de rastreadores y publicidad con las listas de EasyList, que se eligen en Ajustes y se actualizan solas.
- Vídeo y sonido sin instalar nada: YouTube, Shorts, TikTok, Twitch, Dailymotion y Vimeo.
- Juegos de navegador, en 2D y 3D, con teclado, ratón o mando de tipo Xbox.
- Temas claro y oscuro, con colores y fondos a elegir.
- Si una página se cae, se recarga sola y las demás pestañas siguen funcionando.

## Novedades de esta versión

- Diseño nuevo. La pestaña nueva reúne el campo, tus marcadores, lo que más visitas y las últimas páginas bajo una carta náutica inventada, distinta cada día. En ella se puede escribir sin pulsar nada antes.
- Funcionan muchos más juegos de navegador: sonido, gráficos 3D, partidas guardadas, captura del ratón y mandos.
- Los juegos de los portales pueden ponerse a pantalla completa, si el portal lo permite.
- Los juegos se mueven a un ritmo estable de 60 fotogramas por segundo, si el equipo da para ello.
- Las páginas que a veces se quedaban en negro o a medias en la primera visita ya cargan enteras.
- Si una web solo existe sin cifrar (`http`), el navegador avisa y deja elegir si continuar.
- Los lienzos 2D (`<canvas>`) dibujan como en los demás navegadores: filtros, sombras, degradados, patrones y texto, también en árabe y hebreo.
- Las webs pueden dar prioridad a su trabajo (`scheduler.postTask` y `scheduler.yield`), así que responden antes mientras cargan.
- Las transiciones y animaciones CSS se pueden parar, mover, terminar o cancelar desde la página (`getAnimations()`), y las variables CSS registradas también se animan.
- En las pruebas oficiales de compatibilidad ([Web Platform Tests](https://web-platform-tests.org)), pasan enteros 1456 de los 2724 archivos que se prueban. Con la forma de medir anterior, han subido de 1164 a 1391.
- Un anuncio o una página incrustada ya no puede pedir permisos en nombre de la web que visitas, y lo que permites vale solo para esa dirección exacta. Las webs pueden limitar qué funciones usan sus marcos (`Permissions-Policy` y `allow`).
- Las páginas y los juegos incrustados en su propia web tienen ya las mismas funciones que la página que los contiene.
- Funcionan las descargas que indica el servidor, los enlaces con `download` y los archivos que crea la propia página. Si no las has pedido con un clic, o si el archivo es un programa, el navegador pregunta antes.
- Una página cuya dirección acaba en `.pdf` o `.zip` pero no es un archivo se abre, en vez de descargarse.
- Las webs ya no pueden cargar imágenes, scripts ni páginas guardadas en tu equipo o en tu red de Windows.
- La pestaña nueva ya no gasta procesador mientras no haces nada.
- Las webs pueden reproducir sonido y vídeo protegido con PlayReady, el sistema de Microsoft que ya trae Windows. Mira las [limitaciones](#limitaciones): que una web lo use no quiere decir que acepte RustNav.
- Se pueden imprimir páginas o guardarlas en PDF (Ctrl+P), con los estilos que cada web prepara para el papel. En Ajustes, Impresión, se eligen los fondos y los márgenes escritos.
- El bloqueo usa listas de filtros completas en vez de 58 direcciones fijas. Se bajan de easylist.to cada cuatro días.
- Las webs pueden fabricar o cambiar sonido en su propio hilo (`AudioWorklet`), sin cortes aunque la página esté ocupada.
- Las webs pueden grabar en MP4 lo que se dibuja en un lienzo y el sonido que generan (`MediaRecorder`).
- Lo que una web guarda para cargar más rápido (`caches`) sigue ahí al volver a abrir el navegador, y se borra con los datos de sitio.
- Las páginas se colocan más parecido a los demás navegadores: proporciones (`aspect-ratio`), dibujos SVG sin medidas, celdas de tabla, `position: sticky`, subíndices y texto de derecha a izquierda. También funcionan `@scope` y `@starting-style`, y las animaciones de `transform` y `opacity` gastan mucho menos procesador.
- Las animaciones terminan siempre, también cuando el cambio no se nota, y al quitarlas el elemento vuelve a su sitio en vez de quedarse a medias.
- Escribir en las webs funciona como en los demás navegadores: deshacer y rehacer (Ctrl+Z y Ctrl+Y), mover el cursor y seleccionar por palabras, líneas y párrafos, también en los editores de correo o de documentos. El texto del panel de emojis y de los teclados de otros idiomas ya no se pierde.
- Opción nueva, en pruebas y apagada de fábrica: aislar cada sitio en su propio proceso, sin acceso a tus archivos (Ajustes, Privacidad).
- El trabajo que las webs dejan para los ratos libres (`requestIdleCallback`) espera de verdad a que los haya, y al registrar una variable CSS se actualiza lo que ya estaba en pantalla.

## Usarlo

El repositorio no incluye el programa compilado: primero hay que [compilarlo](#compilarlo). Después abre `RustNav\RustNav.exe`. Los dos archivos `.dll` de esa carpeta tienen que estar junto al programa.

| Atajo | Acción |
|---|---|
| Ctrl+T / Ctrl+W | Abrir / cerrar pestaña |
| Ctrl+Mayús+T | Reabrir la última pestaña cerrada |
| Ctrl+Mayús+A | Buscar entre las pestañas |
| Ctrl+L | Ir a una dirección, buscar o dar una orden |
| Ctrl+Mayús+N | Ventana privada |
| Ctrl+D | Guardar en marcadores |
| Ctrl+F | Buscar en la página |
| Ctrl+P | Imprimir |
| Ctrl+H / Ctrl+J | Historial / descargas |
| Ctrl+, | Ajustes |
| F11 | Pantalla completa |

Las pestañas pueden ir arriba o en el lateral, y se fijan con el botón derecho. El color, el tema y el fondo se eligen en Ajustes, Apariencia.

Tus datos se guardan en `%APPDATA%\RustNav`. Si existe la carpeta del nombre anterior (`NavegadorOxido`), se renombra al abrir.

## Memoria y procesador

- Cada pestaña mantiene vivas 3 páginas hacia atrás y 3 hacia delante. Las demás se recargan al volver a ellas.
- Las pestañas que no miras durante 5 minutos liberan su memoria y se recargan al volver. El tiempo se cambia en Ajustes, Rendimiento.
- Las animaciones van a 60 fotogramas por segundo, y a 30 si pasas 10 segundos sin tocar nada o usas otra ventana. A pantalla completa no bajan por no tocar nada. Minimizada, la página no se dibuja.

## Compilarlo

```powershell
.\empaquetar.ps1
```

Necesita Rust, Visual Studio Build Tools (C++), LLVM y Python 3. Copia `.cargo\config.ejemplo.toml` como `.cargo\config.toml` y pon las rutas de tu equipo.

## Pruebas

```powershell
cargo test --release --features pruebas
```

- `tests\fallos.rs` abre el navegador de verdad y provoca fallos en sus páginas: las demás pestañas tienen que seguir vivas.
- `tests\memoria_compartida.rs` pasa memoria compartida de WebAssembly, la de los juegos con hilos, a WebGL, `TextDecoder`, `fetch` y demás: tiene que funcionar o dar un `TypeError`, según diga la norma.
- `tests\directo.rs` comprueba los vídeos en directo, que duran «infinito»; `tests\descargas_cortadas.rs`, que un archivo que llega a medias dé error y no se guarde en la caché, y `tests\indices.rs`, los índices únicos de las bases de datos.
- `tests\imagenes.rs` comprueba que las imágenes y los marcos con `loading=lazy` esperan a estar cerca de la pantalla y siempre acaban cargando, también dentro de otra web; `tests\portapapeles.rs`, que las webs solo puedan copiar tras una pulsación y nunca leer lo copiado.
- `tests\pantalla.rs` pregunta a Windows si la pantalla se queda encendida con un vídeo en marcha o con `navigator.wakeLock`, y si deja de estarlo en pausa, al terminar, al cambiar de pestaña o al quitar el marco. Mientras dura, ningún otro programa puede estar reproduciendo un vídeo.
- `tests\encaje.rs` comprueba que los carruseles y las páginas con `scroll-snap` acaban encajados al moverlos con código o con la rueda del ratón, que siguen encajados al cambiar de medidas, y que `scroll-padding` y `scroll-margin` dejan el sitio que piden.
- `tests\lienzo.rs` comprueba en el lienzo 2D los filtros, los patrones, los degradados, los trazos, la lectura de píxeles y el texto, también el árabe y el hebreo.
- `tests\tareas.rs` comprueba las tareas con prioridad (`scheduler.postTask` y `scheduler.yield`): el orden, las esperas, las cancelaciones y lo que se hereda, en la página, entre marcos y en segundo plano.
- `tests\animaciones.rs` comprueba las transiciones y animaciones CSS manejadas desde la página (`getAnimations()`: pararlas, moverlas, terminarlas, cancelarlas), sus avisos y las variables CSS animadas.
- `tests\archivos_locales.rs` comprueba que una web no pueda abrir nada del equipo y que las páginas guardadas en el disco sigan usando los archivos que tienen al lado; `tests\reposo.rs`, que la pestaña nueva no gaste procesador.
- `tests\campo.rs` usa el campo de direcciones como una persona: cambia de pestaña, abre los ajustes, se arrepiente con Esc y escribe en la pestaña nueva.
- `tests\editores.rs` escribe con teclas de verdad en campos y en zonas editables: mover el cursor, borrar, cortar, pegar y deshacer.
- `tests\aislado.rs` comprueba que cada sitio aislado va en su proceso, encerrado, y que uno que se cae no arrastra a los demás. `tests\juego.rs` comprueba la captura del ratón.
- `tests\descargas.rs` comprueba cada tipo de descarga, las que necesitan permiso y las que no deben empezar.
- `tests\permisos.rs` comprueba qué puede usar cada marco, y `tests\marcos.rs`, que dentro de los marcos también funciona lo que añade el navegador.
- `tests\imprimir.rs` comprueba lo que sale en el papel: dónde se corta cada hoja, los estilos para imprimir, los marcos y que la página no note nada más.
- `tests\filtros.rs` comprueba que las reglas de las listas se apliquen según quién pide cada archivo y de qué tipo es.
- `tests\protegido.rs` comprueba el contenido protegido: qué se concede a las páginas y que un sonido y un vídeo cifrados se reproduzcan enteros con una licencia. Usa el servidor de pruebas público de Microsoft; sin conexión, esa parte se salta y lo dice.
- `tests\estilos.rs` comprueba que los estilos se pongan al día cuando cambia la página (`:has()`, `@scope`, `@starting-style`, hojas importadas); `tests\medidas.rs`, lo que mide y dónde queda cada caja, y `tests\historial.rs`, lo que pasa al ir atrás y adelante.
- `tests\procesadores.rs` comprueba el sonido hecho por la página en su propio hilo; `tests\grabacion.rs`, que lo grabado se vea y se oiga como el original, y `tests\almacen.rs`, que lo guardado en `caches` se encuentre y siga ahí en otra visita.
- `python pruebas\avisos.py` busca fallos de seguridad publicados de las librerías que usa RustNav. `.github\workflows` lo repite en GitHub cada lunes y con cada cambio, y además compila el navegador y pasa todas estas pruebas.
- `pruebas\wpt` pasa en RustNav pruebas oficiales de [Web Platform Tests](https://web-platform-tests.org), compara dos versiones y dice qué falla aquí y no en Firefox ni en Chrome. `base.jsonl.gz` es el último resultado completo.
- `pruebas\minimos` tiene casos cortos de compatibilidad, uno por función.

## Cambios en librerías ajenas

En `vendor\` hay veintiséis librerías con cambios; `vendor\PARCHES.md` los lista archivo por archivo, con su motivo, y se rehace con `python pruebas\parches.py`. En el código están señalados como «Cambio local de Oxido», el nombre anterior del navegador:

- `servo`: avisa a la ventana de las descargas y de lo que se quiere imprimir (`webview_delegate.rs`).
- `mozangle`: presenta la imagen con el modo «flip» de DirectX. Sin él, la ventana sale en blanco en algunos equipos. Con vídeo protegido, además, la ventana pasa a ser transparente donde va ese vídeo, porque lo dibuja Windows por debajo.
- `servo-wakelock`: en Windows mantiene de verdad la pantalla encendida; el original no hacía nada. La piden los vídeos que se están viendo (no la música ni los adornos mudos) y `navigator.wakeLock`, y se suelta al ocultar, cerrar o fallar la página.
- `servo-script` y `servo-script-bindings`: añaden lo que usan las webs y faltaba: vídeo por fragmentos (`MediaSource`), animaciones desde JavaScript (también las de CSS, con `getAnimations()`), sonido en un hilo propio (`AudioWorklet`), grabación (`MediaRecorder`), `caches`, `requestIdleCallback`, tareas con prioridad (`scheduler`), `document.all`, desplazamiento suave y encajado (`scroll-snap`), cuadros de diálogo, marcos con nombre entre webs distintas, tiempos de carga, captura del ratón, mandos y pantalla completa desde marcos de otra web (`dom/document/fullscreen_frames.rs`), imágenes y marcos que esperan a estar cerca de la pantalla (`loading=lazy`), aviso a la página cuando deja de verse (`visibilitychange`) el portapapeles, solo para copiar y tras una pulsación, y el contenido protegido (Encrypted Media Extensions, `dom/media/mediakey*.rs`). Corrigen listas desplegables, campos de formulario y WebGL, y preparan los SVG con los estilos de la página (`dom/svg/serializador.rs`). La memoria compartida de WebAssembly ya no tumba la página: se copia solo el trozo que hace falta (`buffer_source.rs`).
- `servo-embedder-traits`, `servo-constellation-traits` y `servo-script-traits`: los mensajes para imprimir. El reparto en hojas está en `servo-layout\printing.rs`, y lo que hace la página mientras tanto, en `servo-script\dom\window\printing.rs`.
- `servo-constellation`: al pedir otra dirección, cancela la que aún está cargando. Si una página se cae, se recarga sola y no arrastra a las demás.
- `servo-layout` y `servo-layout-api`: estilo dentro de `<svg>`, máscaras y recortes, columnas, listas y contadores, puntos suspensivos, `contain`, `:has()`, medidas de flex, tablas y campos de texto. Un fallo al maquetar ya no deja la página en blanco.
- `stylo` y `stylo_atoms`: reglas `@container`, `@counter-style`, `scroll-snap`, `scroll-padding`, `scroll-margin` y otras propiedades de CSS, y el control de las animaciones CSS desde la página.
- `servo-fonts`: parte las palabras largas y reconoce los nombres y las medidas de las fuentes de Windows.
- `servo-canvas` y `servo-canvas-traits`: sombras, filtros (`filter`), degradados cónicos, patrones, imágenes suavizadas y grosor de las letras en los lienzos 2D.
- `servo-webgl`: texturas 3D y otras funciones de WebGL 2.
- `servo-media-audio`: compresor de sonido, y un bloque en silencio ya no tumba el audio.
- `servo-net` y `servo-net-traits`: dibujan los SVG sin parpadeo, también los animados, y respetan sus proporciones. Un archivo que se pide dos veces mientras baja ya no llega vacío la segunda, y uno que se corta a medias es un error de red y no se queda en la caché (`http_loader.rs`). Los archivos del equipo solo se entregan a páginas del equipo (`fetch/methods.rs`). Las descargas van directas a la ventana, sin pasar por la página (`download.rs`).
- `servo-paint` y `servo-paint-api`: mueven lo animado con `transform` y `opacity` sin volver a dibujar la página.
- `servo-storage` y `servo-storage-traits`: guardan `caches` en el disco (`cache_storage.rs`) y los índices en las bases de datos de las páginas. Cancelar una a medio crear ya no la bloquea, y un índice único se comprueba al crearlo.
- `ipc-channel`: reparte los accesos a memoria y canales desde el navegador, y arranca encerrados los procesos de las páginas cuando se aíslan los sitios.
- `servo-default-resources`: páginas de error en español.

Al actualizar Servo hay que volver a aplicarlos o quitarlos de `[patch.crates-io]` en `Cargo.toml`.

Además, `src\compat.js` completa en cada página algunas funciones de JavaScript que el motor no trae, y `medios\` reproduce vídeo y sonido con los descodificadores de Windows (no hace falta instalar nada), también los protegidos con PlayReady. `cifrado\` guarda las webs sin cifrar que has aceptado, hasta que cierras el navegador.

El navegador se identifica ante las webs como Firefox. Con el nombre propio o el de Servo, algunas niegan la entrada (Canva y WhatsApp, por ejemplo).

## Limitaciones

- Del contenido protegido (DRM) solo admite PlayReady. Widevine, el sistema de Google que usan casi todas las webs fuera de Edge, necesita un acuerdo con Google. No se ha comprobado que Netflix, Spotify ni otros servicios funcionen: cada uno decide qué navegadores acepta, y Netflix no menciona este.
- Las capturas de pantalla dejan en negro el vídeo protegido (lo hace Windows). Las licencias no se guardan para ver sin conexión.
- El bloqueo de publicidad impide que se cargue, pero no quita el hueco que deja en la página.
- Las descargas no se pueden pausar ni continuar si se cortan.
- Lo impreso es una imagen de cada hoja: en un PDF no se puede seleccionar el texto. No hay vista previa y no se hace caso a los márgenes que pida la web (`@page`).
- Las webs no funcionan sin conexión, porque no hay *service workers*, y no pueden usar la cámara ni el micrófono. Lo que graban sale en MP4, no en WebM.
- No tiene extensiones, gestor de contraseñas ni geolocalización.
- Algunas webs complejas se ven o funcionan peor que en Chrome o Firefox, o gastan más procesador. Del motor faltan, entre otras cosas, `subgrid`, el texto vertical, la división de palabras con guion, el estilo de las barras de desplazamiento y WebGL en segundo plano.
- Hay juegos que aún no funcionan o no se han probado. Los más pesados pueden ocupar varios GB de memoria.
- Algunas webs piden demostrar que no eres un robot más a menudo que con un navegador conocido.
- De fábrica, las páginas no están aisladas en una caja de arena. La opción «Aislar los sitios (en pruebas)» les quita el acceso a tus archivos, pero aún no protege del todo un sitio de otro, no reproduce vídeo protegido y no usa las fuentes instaladas solo para tu usuario. Para banca y cuentas delicadas usa un navegador con aislamiento completo.
- En los editores de las webs se pega solo el texto, sin formato ni imágenes.

## Licencia

[Mozilla Public License 2.0](LICENSE). Las librerías de `vendor\` conservan la suya.
