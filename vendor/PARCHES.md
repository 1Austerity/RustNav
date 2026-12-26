# Cambios locales en librerías ajenas

Generado con `python pruebas/parches.py`; no se edita a mano. Un archivo puede tener varios
cambios: aquí sale el primero y los demás están en el código, con «Cambio local de Oxido».

Archivos sin explicar: 0.

| Librería | Versión | Archivos | Líneas |
|---|---|---|---|
| [ipc-channel](#ipc-channel) | 0.23.2 | 10 | +1472 −948 |
| [mozangle](#mozangle) | 0.7.1 | 5 | +50 −4 |
| [servo](#servo) | 0.9.0 | 5 | +167 −22 |
| [servo-canvas](#servo-canvas) | 0.9.0 | 8 | +1038 −381 |
| [servo-canvas-traits](#servo-canvas-traits) | 0.9.0 | 2 | +221 −7 |
| [servo-constellation](#servo-constellation) | 0.9.0 | 6 | +436 −43 |
| [servo-constellation-traits](#servo-constellation-traits) | 0.9.0 | 3 | +463 −1 |
| [servo-default-resources](#servo-default-resources) | 0.9.0 | 3 | +19 −9 |
| [servo-embedder-traits](#servo-embedder-traits) | 0.9.0 | 3 | +94 −3 |
| [servo-fonts](#servo-fonts) | 0.9.0 | 5 | +180 −23 |
| [servo-layout](#servo-layout) | 0.9.0 | 45 | +7345 −892 |
| [servo-layout-api](#servo-layout-api) | 0.9.0 | 3 | +64 −2 |
| [servo-media-audio](#servo-media-audio) | 0.9.0 | 14 | +784 −30 |
| [servo-net](#servo-net) | 0.9.0 | 11 | +1080 −145 |
| [servo-net-traits](#servo-net-traits) | 0.9.0 | 3 | +73 −1 |
| [servo-paint](#servo-paint) | 0.9.0 | 4 | +81 −7 |
| [servo-paint-api](#servo-paint-api) | 0.9.0 | 2 | +81 −4 |
| [servo-script](#servo-script) | 0.9.0 | 210 | +23298 −3033 |
| [servo-script-bindings](#servo-script-bindings) | 0.9.0 | 78 | +1518 −186 |
| [servo-script-traits](#servo-script-traits) | 0.9.0 | 1 | +25 −1 |
| [servo-storage](#servo-storage) | 0.9.0 | 6 | +1256 −387 |
| [servo-storage-traits](#servo-storage-traits) | 0.9.0 | 5 | +266 −23 |
| [servo-wakelock](#servo-wakelock) | 0.9.0 | 1 | +31 −7 |
| [servo-webgl](#servo-webgl) | 0.9.0 | 1 | +209 −0 |
| [stylo](#stylo) | 0.25.0 | 19 | +1100 −156 |
| [stylo_atoms](#stylo_atoms) | 0.25.0 | 1 | +14 −0 |

## ipc-channel

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `.github/workflows/main.yml` | +0 −94 | Borrado |
| `.gitignore` | +0 −6 | Borrado |
| `Cargo.toml` | +10 −42 | `serde` y `static_assertions` son de las pruebas |
| `src/ipc.rs` | +37 −0 | Arranca un proceso que no podrá abrir ningún otro, y devuelve el canal para hablarle |
| `src/platform/mod.rs` | +3 −0 | Procesos que no pueden abrir otros (ver windows/broker.rs) |
| `src/platform/test.rs` | +1 −4 | En Windows ya no falla, porque lo recoge quien lee el mensaje |
| `src/platform/windows/broker.rs` (nuevo) | +706 −0 | El navegador guarda y reparte los accesos que viajan entre procesos |
| `src/platform/windows/mod.rs` | +254 −317 | Lleva resguardos, no identificadores |
| `src/platform/windows/tests.rs` | +439 −479 | El reparto de accesos que hace el navegador (ver broker.rs) |
| `src/test.rs` | +22 −6 | El proceso hijo toma su enlace con el padre antes que nada (ver broker.rs) |

## mozangle

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `gfx/angle/checkout/src/libANGLE/renderer/d3d/NativeWindowD3D.h` | +4 −0 | La aplicacion pide que la ventana pueda tener partes transparentes, para ensenar debajo el video protegido, que solo puede dibujar Windows |
| `gfx/angle/checkout/src/libANGLE/renderer/d3d/SurfaceD3D.cpp` | +2 −1 | La segunda condicion, ver wantsTransparency() |
| `gfx/angle/checkout/src/libANGLE/renderer/d3d/d3d11/SwapChain11.cpp` | +2 −1 | Salvo que haya que rehacerla con transparencia |
| `gfx/angle/checkout/src/libANGLE/renderer/d3d/d3d11/win32/NativeWindow11Win32.cpp` | +39 −2 | La aplicacion lo pide con una propiedad de la ventana |
| `gfx/angle/checkout/src/libANGLE/renderer/d3d/d3d11/win32/NativeWindow11Win32.h` | +3 −0 | Sin más detalle |

## servo

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `lib.rs` | +3 −1 | Descargas |
| `servo.rs` | +65 −18 | Descargas |
| `site_data_manager.rs` | +42 −1 | IndexedDB y `caches`, que comparten sitio y cuota |
| `webview.rs` | +24 −1 | La página pierde la captura del ratón que se le había dado en [`WebViewDelegate::request_pointer_lock`] |
| `webview_delegate.rs` | +33 −1 | La página ha empezado una descarga |

## servo-canvas

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `backend.rs` | +33 −9 | Cambio local de Oxido: pinta la silueta de `surface` desenfocada y del color de la sombra, |
| `canvas_data.rs` | +290 −269 | A partir de aquí una sombra ya no se distingue de otra más difusa, pero cada vez ocupa más |
| `canvas_paint_thread.rs` | +4 −1 | Imágenes de medidas o posición con decimales |
| `filters.rs` (nuevo) | +300 −0 | Los filtros de `filter` en el lienzo 2D |
| `lib.rs` | +1 −0 | Declara `filters` |
| `peniko_conversions.rs` | +28 −2 | Los colores intermedios se calculan sin premultiplicar |
| `vello_backend.rs` | +23 −18 | Este dibujante no se usa; solo sigue a los cambios de `GenericDrawTarget` |
| `vello_cpu_backend.rs` | +359 −82 | Un patrón tiene su propia transformación, que hay que deshacer después |

## servo-canvas-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `canvas.rs` | +139 −6 | El camino que se traza |
| `webgl.rs` | +82 −1 | Copia lo que se ve del lienzo, de arriba abajo, sea cual sea el búfer que tenga enlazado la página |

## servo-constellation

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `constellation.rs` | +352 −23 | Una página que se imprime |
| `event_loop.rs` | +3 −1 | Con qué proceso acaba cada grupo de páginas, para saber cuáles recargar si se cae |
| `process_manager.rs` | +41 −9 | En Windows el proceso lo crea ipc-channel, para que no herede nada (ver broker.rs) |
| `sandboxing.rs` | +31 −8 | En Windows, el proceso de una página recibe su canal al nacer |
| `session_history.rs` | +4 −2 | La entrada actual es la más cercana de cada lista, la última; antes se cambiaba la más lejana |
| `tracing.rs` | +5 −0 | La impresión |

## servo-constellation-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `from_script_message.rs` | +18 −0 | [derive(Clone, Copy, Debug, Deserialize, Serialize)] |
| `lib.rs` | +6 −1 | La ventana ha soltado el ratón que tenía una de las páginas |
| `permissions_policy.rs` (nuevo) | +439 −0 | Qué funciones delicadas puede usar cada documento |

## servo-default-resources

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `resources/badcert.html` | +8 −5 | Páginas de error en español y con el aspecto del navegador |
| `resources/crash.html` | +4 −2 | Páginas de error en español y con el aspecto del navegador |
| `resources/neterror.html` | +7 −2 | Páginas de error en español y con el aspecto del navegador |

## servo-embedder-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `embedder_controls.rs` | +4 −0 | Whether or not the element this context menu was activated for was a link |
| `input_events.rs` | +44 −3 | Cambio local de Oxido |
| `lib.rs` | +46 −0 | Cómo se prepara una página para imprimirla |

## servo-fonts

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `font.rs` | +19 −5 | Posición de esta letra en los ejes de su archivo (grosor, ancho…), normalizada como F2Dot14 |
| `font_context.rs` | +25 −10 | Reglas `@font-face` que ya terminaron de cargar, con su resultado, a la espera de que el hilo de la página lo anuncie en `document.fonts` |
| `glyph.rs` | +83 −0 | Los glifos en el orden en que se leen |
| `platform/windows/font.rs` | +29 −7 | Ascendente, descendente y separación se redondean por separado |
| `platform/windows/font_list.rs` | +24 −1 | Las sustituciones que Windows trae de serie en `HKLM\Software\Microsoft\Windows NT\CurrentVersion\FontSubstitutes` |

## servo-layout

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `Cargo.toml` | +4 −0 | Los estados de los elementos, para `:has()` |
| `context.rs` | +34 −1 | Se activa al ver una caja con `scroll-snap-type` |
| `counter_representation.rs` (nuevo) | +530 −0 | Cómo se escribe el valor de un contador en cada estilo, tanto en los que trae el navegador como en los que define la página con `@counter-style` |
| `counters.rs` (nuevo) | +414 −0 | Contadores de CSS, numeración de listas y comillas anidadas |
| `display_list/background.rs` | +50 −11 | Si la capa solo se ve a través del texto (`background-clip: text`) |
| `display_list/composited.rs` (nuevo) | +408 −0 | Animar `transform` u `opacity` sin rehacer el dibujo |
| `display_list/gradient.rs` | +133 −25 | La geometría y los colores de un degradado, sin pasar por WebRender |
| `display_list/mask.rs` (nuevo) | +1464 −0 | `mask-image`, `clip-path` con `polygon()` o `path()` y `background-clip: text` |
| `display_list/mod.rs` | +215 −62 | Se imprime sin los fondos que no pidan salir en el papel |
| `display_list/native_control.rs` (nuevo) | +262 −0 | Dibujo de los controles de formulario que la página no ha rediseñado |
| `display_list/paint_traversal.rs` | +13 −1 | El fondo que rellena el texto, con `background-clip: text` |
| `display_list/stacking_context.rs` | +150 −32 | La parte de un contenedor con desplazamiento donde se pegan los elementos con `position: sticky`: su tamaño y su relleno, que no se tapa |
| `dom.rs` | +29 −0 | Lo que se ve de un texto, letra a letra, y de qué parte del nodo sale cada una |
| `dom_traversal.rs` | +69 −11 | Una imagen rota con texto alternativo se comporta como ese texto, con el icono delante |
| `flexbox/layout.rs` | +90 −213 | La línea base se midió con los márgenes `auto` a cero |
| `flow/columns.rs` (nuevo) | +518 −0 | Contenido en varias columnas (`column-count` y `column-width`) |
| `flow/construct.rs` | +17 −0 | Una zona editable vacía tiene la altura de una línea, y en ella el cursor |
| `flow/inline/construct.rs` | +46 −3 | Una primera letra con `float` (la capitular de muchos artículos) es una caja flotante de verdad |
| `flow/inline/ellipsis.rs` (nuevo) | +341 −0 | `text-overflow: ellipsis` y `-webkit-line-clamp` |
| `flow/inline/inline_box.rs` | +2 −8 | El espacio entre líneas no forma parte de la caja (CSS Inline 3, «inline-sizing») |
| `flow/inline/line.rs` | +6 −3 | Sin el hueco entre líneas, como en los demás navegadores |
| `flow/inline/mod.rs` | +139 −22 | Cuánto bajan y suben los subíndices y superíndices, respecto al tamaño de letra de su padre |
| `flow/inline/text_run.rs` | +39 −2 | `overflow-wrap` y `word-break: break-word` |
| `flow/mod.rs` | +133 −9 | La separación entre la viñeta y el texto |
| `formatting_contexts.rs` | +99 −3 | Una celda sigue siendo una celda al cambiar su contenido |
| `fragment_tree/base_fragment.rs` | +20 −1 | Cuánto lo ha movido y acortado el reparto en columnas |
| `fragment_tree/box_fragment.rs` | +16 −1 | Los campos de texto y los botones se apoyan en su texto aunque recorten lo que no cabe, como en los demás navegadores |
| `fragment_tree/fragment.rs` | +125 −0 | La parte que no se pinta por `text-overflow` o `line-clamp` |
| `fragment_tree/fragment_tree.rs` | +20 −0 | Recorre todo lo que se desplaza con el documento |
| `has_invalidation.rs` (nuevo) | +331 −0 | Qué elementos hay que volver a calcular por `:has()` y por `:nth-child(… of …)` cuando cambia otra parte del documento |
| `layout_box_base.rs` | +12 −1 | El ancho de un contenedor no puede depender de lo que hay dentro |
| `layout_impl.rs` | +398 −24 | Alguna caja ha tenido `scroll-snap-type` |
| `lib.rs` | +5 −0 | Declara `counter_representation`, `counters`, `has_invalidation`, `printing` |
| `lists.rs` | +23 −80 | El valor real de la lista y los estilos de la página |
| `positioned.rs` | +41 −4 | Con `aspect-ratio`, un eje sin medida propia sale del otro en vez de ocupar todo el hueco |
| `printing.rs` (nuevo) | +257 −0 | <https://drafts.csswg.org/css-break/>, only for printed sheets |
| `query.rs` | +224 −13 | Los rectángulos que ocupan los caracteres de `range` de un nodo de texto, uno por cada trozo de línea |
| `replaced.rs` | +71 −8 | Un dibujo vectorial puede no tener medidas propias, y entonces el tamaño lo decide el hueco |
| `sizing.rs` | +48 −10 | Sin uso desde los cambios de flex, pero es parte de la norma |
| `style_ext.rs` | +68 −4 | Si la caja crece cuando lo que hay dentro no cabe en la medida que sale de la proporción |
| `stylesheets/servo.css` | +201 −256 | Medidas, colores y tipo de letra de los controles iguales a los de los navegadores más usados, porque las páginas cuentan con ellos |
| `stylesheets/user-agent.css` | +2 −0 | Un cuadro de diálogo abierto se ve |
| `table/layout.rs` | +142 −75 | Maqueta el contenido de una celda |
| `taffy/layout.rs` | +16 −5 | Una imagen estirada a lo alto toma el ancho de su proporción |
| `traversal.rs` | +120 −4 | Se ha visto algún elemento con `container-type` |

## servo-layout-api

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `layout_damage.rs` | +4 −1 | Ver `ServoRestyleDamage::COMPOSITED` en stylo |
| `layout_node.rs` | +8 −0 | Si el cursor está en la línea vacía de este elemento, que es un `<br>` o una zona editable sin nada dentro |
| `lib.rs` | +52 −1 | Los caracteres que pinta este nodo de texto, cada uno con la parte del texto del documento de la que sale |

## servo-media-audio

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `analyser_node.rs` | +6 −2 | La última posición es la muestra más reciente, no la anterior |
| `audio_node.rs` | +18 −1 | Ya ha sonado entero y no puede volver a hacerlo |
| `block.rs` | +6 −4 | Un bloque en silencio no tiene datos, y leerlo tumbaba el hilo de sonido (y con él todo el audio de la página) |
| `buffer_source_node.rs` | +5 −0 | https://webaudio.github.io/web-audio-api/#looping-AudioBufferSourceNode |
| `compressor_node.rs` (nuevo) | +201 −0 | Servo no trae este nodo, y casi todos los juegos lo ponen al final para que no sature el sonido |
| `constant_source_node.rs` | +5 −0 | Sin más detalle |
| `context.rs` | +22 −0 | Avisa de que la página ha soltado el nodo, para poder liberarlo |
| `graph.rs` | +145 −6 | Hasta el final de la estructura: Servo no libera ningún nodo y busca ciclos en cada bloque, así que un juego iba más lento con cada sonido |
| `lib.rs` | +3 −0 | Sin más detalle |
| `oscillator_node.rs` | +5 −0 | Sin más detalle |
| `param.rs` | +8 −0 | Los de DynamicsCompressorNode |
| `render_thread.rs` | +34 −14 | La página ya no tiene este nodo (ver `AudioGraph::release`) |
| `wave_shaper_node.rs` | +15 −3 | Cambio local de Oxido: con cuántos canales se crearon `upsampler` y `downsampler` |
| `worklet_node.rs` (nuevo) | +311 −0 | El nodo cuyo sonido calcula el código de la página |

## servo-net

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `Cargo.toml` | +5 −41 | Sin las dependencias de tests/ (y sin ellas, ese grupo de pruebas), Cargo deja pasar las que están dentro de la librería: cargo test -p servo-net --lib |
| `decoder.rs` | +35 −9 | Sin longitud ni trozos, el cuerpo acaba al cerrarse la conexión |
| `download.rs` (nuevo) | +361 −0 | Descargas |
| `embedder.rs` | +4 −0 | Una respuesta que se guarda en vez de enseñarse (ver download.rs) |
| `fetch/methods.rs` | +60 −8 | La respuesta es ahora una descarga y ya no depende de la página |
| `hsts.rs` | +15 −4 | `exempt` dice qué sitios ha aceptado el usuario sin cifrar |
| `http_cache.rs` | +4 −1 | Una descarga cortada deja un error de red y la copia marcada; quien la esperaba tiene que pedirla otra vez |
| `http_loader.rs` | +62 −9 | Lo guardado puede estar aún bajando (por ejemplo, si lo pidió el adelanto de scripts) |
| `image_cache.rs` | +524 −72 | Memoria para los dibujos vectoriales que usan los lienzos |
| `lib.rs` | +2 −0 | Descargas |
| `resource_thread.rs` | +8 −1 | Las descargas no llegan a la página |

## servo-net-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `image_cache.rs` | +42 −0 | Lo que el dibujo dice de su tamaño |
| `lib.rs` | +3 −0 | La conexión se cortó antes de recibir el cuerpo entero |
| `request.rs` | +28 −1 | Qué se hace si la respuesta es un archivo y no una página |

## servo-paint

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `paint.rs` | +6 −0 | Handle messages sent to `Paint` during the shutdown process |
| `painter.rs` | +37 −4 | Lo que cambia sin lista de dibujo nueva |
| `pipeline_details.rs` | +36 −3 | Los valores que han cambiado desde la última lista de dibujo (ver [`CompositedUpdate`]) |
| `tracing.rs` | +2 −0 | Animaciones de `transform` y `opacity` sin rehacer el dibujo |

## servo-paint-api

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `display_list.rs` | +62 −3 | Transformaciones y opacidades que cambian sin que haga falta una lista de dibujo nueva |
| `lib.rs` | +19 −1 | Ver [`CompositedUpdate`] |

## servo-script

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `Cargo.toml` | +9 −0 | Medidas de los trazos SVG (ya la usaba el motor) |
| `css/stylesheet_loader.rs` | +16 −3 | Cada hoja lleva su permiso de lectura |
| `dom/abort/abortcontroller.rs` | +2 −1 | Visible para `TaskController`, que hereda de aquí |
| `dom/abort/abortsignal.rs` | +91 −11 | <https://wicg.github.io/scheduling-apis/#task-handle-abort-steps> |
| `dom/animations/animation.rs` | +934 −34 | El motor traía solo el esqueleto (`animate()` no animaba nada y faltaban `play`, `pause`, `cancel`…) |
| `dom/animations/animationeffect.rs` | +197 −26 | La animación que usa este efecto |
| `dom/animations/cssanimation.rs` (nuevo) | +44 −0 | <https://drafts.csswg.org/css-animations-2/#the-CSSAnimation-interface> |
| `dom/animations/csstransition.rs` (nuevo) | +44 −0 | <https://drafts.csswg.org/css-transitions-2/#the-CSSTransition-interface> |
| `dom/animations/documenttimeline.rs` | +4 −1 | Con la misma precisión que `performance.now()`, para que coincida con lo que reciben las funciones de `requestAnimationFrame` |
| `dom/animations/keyframeeffect.rs` | +664 −85 | Los fotogramas clave ya convertidos en valores que se pueden interpolar |
| `dom/animations/mod.rs` | +2 −0 | Declara `cssanimation`, `csstransition` |
| `dom/audio/audiocontext.rs` | +9 −1 | Como en los demás navegadores, nada suena hasta que el usuario toca la página (ver también `AudioScheduledSourceNode::Start`) |
| `dom/audio/audionode.rs` | +13 −0 | Al desaparecer, avisa al hilo del sonido de que puede liberar el nodo |
| `dom/audio/audioparammap.rs` (nuevo) | +58 −0 | Sin más detalle |
| `dom/audio/audioscheduledsourcenode.rs` | +3 −0 | Sin más detalle |
| `dom/audio/audioworklet.rs` (nuevo) | +199 −0 | Sonido calculado por el código de la página en su propio hilo |
| `dom/audio/audioworkletglobalscope.rs` (nuevo) | +586 −0 | Los objetos que recibe `process()` |
| `dom/audio/audioworkletnode.rs` (nuevo) | +245 −0 | Más entradas o salidas de las que nadie necesita, para no reservar memoria sin límite |
| `dom/audio/audioworkletprocessor.rs` (nuevo) | +52 −0 | Solo se construye desde un `AudioWorkletNode`, que es quien deja preparado el puerto |
| `dom/audio/baseaudiocontext.rs` | +68 −0 | Resume promises which are soon to be fulfilled by a queued task |
| `dom/audio/dynamicscompressornode.rs` (nuevo) | +149 −0 | Ver `compressor_node.rs` en servo-media-audio |
| `dom/audio/mod.rs` | +7 −0 | Declara `audioparammap`, `audioworklet`, `audioworkletglobalscope`, `audioworkletnode`, `audioworkletprocessor`, `dynamicscompressornode`, `waveshapernode` |
| `dom/audio/waveshapernode.rs` (nuevo) | +159 −0 | Servo ya tiene el nodo por dentro, pero no se lo ofrece a la página |
| `dom/bindings/error.rs` | +3 −2 | También lo usa el sonido con procesadores propios (AudioWorklet) |
| `dom/bindings/function.rs` | +2 −1 | Un fallo no puede atravesar el motor de JavaScript |
| `dom/bindings/mod.rs` | +6 −2 | Memoria compartida (`MaybeShared…`) y fallos de Rust que no pueden atravesar C++ (`panic`) |
| `dom/bindings/panic.rs` (nuevo) | +19 −0 | Para las funciones a las que llama directamente el motor de JavaScript |
| `dom/bindings/structuredclone.rs` | +132 −107 | Un fallo de Rust no puede atravesar C++; se aparta y se retoma al volver |
| `dom/canvas/2d/canvas_state.rs` | +741 −194 | Cantidad y unidad de `letterSpacing` y `wordSpacing` |
| `dom/canvas/2d/canvasgradient.rs` | +9 −1 | Degradados cónicos |
| `dom/canvas/2d/canvasrenderingcontext2d.rs` | +115 −2 | Estilos de texto, filtros, degradados cónicos e `isPointInStroke` |
| `dom/canvas/2d/offscreencanvasrenderingcontext2d.rs` | +115 −2 | Lo mismo que en `canvasrenderingcontext2d.rs` |
| `dom/canvas/2d/paintrenderingcontext2d.rs` | +34 −1 | Lo mismo que en `canvasrenderingcontext2d.rs` |
| `dom/caret_text.rs` (nuevo) | +900 −0 | El texto por el que se mueve el cursor, tal como se ve: sin los espacios que no se pintan, con un salto entre bloques y con un hueco por cada imagen o control |
| `dom/characterdata/characterdata.rs` | +12 −0 | Los caracteres que se pintan, cada uno con la parte del texto de la que sale |
| `dom/clipboard/clipboard.rs` | +88 −3 | Leer el portapapeles exige preguntar a la persona, y el motor no tiene ese permiso |
| `dom/clipboard/clipboarditem.rs` | +11 −0 | Lo que haya con este tipo, para `Clipboard.write()` |
| `dom/css/css.rs` | +10 −2 | Cambia lo que vale esa variable en los estilos ya hechos |
| `dom/css/cssconditionrule.rs` | +4 −0 | Reglas `@container` |
| `dom/css/csscontainerrule.rs` (nuevo) | +116 −0 | Reglas `@container` desde JavaScript |
| `dom/css/csscounterstylerule.rs` (nuevo) | +81 −0 | Las reglas `@counter-style`, y cualquier otra que aún no tenga su propia clase, para que una página pueda recorrer sus hojas de estilo sin que falle |
| `dom/css/cssgroupingrule.rs` | +7 −0 | Reglas `@scope` y `@starting-style` |
| `dom/css/cssimportrule.rs` | +87 −4 | Lo que devuelve `styleSheet` |
| `dom/css/cssrule.rs` | +62 −26 | Ninguna regla puede hacer fallar a la página |
| `dom/css/cssscoperule.rs` (nuevo) | +102 −0 | La regla `@scope` vista desde JavaScript |
| `dom/css/cssstartingstylerule.rs` (nuevo) | +86 −0 | La regla `@starting-style` vista desde JavaScript |
| `dom/css/cssstylesheet.rs` | +84 −7 | La regla `@import` que trajo esta hoja |
| `dom/css/fontface.rs` | +31 −10 | Lo que la regla no dice vale su valor inicial, no texto vacío |
| `dom/css/fontfaceset.rs` | +55 −2 | Ver `ScriptThread::anunciar_letras_cargadas` |
| `dom/css/mod.rs` | +4 −0 | Declara `csscounterstylerule`, `cssscoperule`, `cssstartingstylerule`, `csscontainerrule` |
| `dom/css/stylesheet.rs` | +6 −0 | La hoja que importa a esta |
| `dom/document/animation_manager.rs` | +504 −11 | Las animaciones hechas con `animate()` que están en marcha |
| `dom/document/document.rs` | +438 −54 | Un desplazamiento suave en marcha |
| `dom/document/document_embedder_controls.rs` | +27 −1 | The node that this menu was triggered on |
| `dom/document/document_event_handler.rs` | +203 −9 | El elemento que ha capturado el ratón, y el número que le ha dado la ventana |
| `dom/document/document_overlay_handler.rs` | +14 −14 | La lista se corta en las páginas de otro sitio, que se avisan aparte |
| `dom/document/documentorshadowroot.rs` | +47 −4 | Un `@scope` sin selector vale para el elemento que contiene la hoja |
| `dom/document/editing.rs` | +334 −31 | `execCommand` avisa a la página sin decirle qué se escribe ni dónde |
| `dom/document/focus.rs` | +158 −11 | Los elementos con `autofocus` que esperan su turno |
| `dom/document/fullscreen_frames.rs` (nuevo) | +254 −0 | Pantalla completa en marcos de otro sitio |
| `dom/document/mod.rs` | +4 −1 | Sin más detalle |
| `dom/document/permissions_policy.rs` (nuevo) | +82 −0 | Qué funciones delicadas puede usar cada documento |
| `dom/element/element.rs` | +557 −130 | Vuelve a calcular el estilo del elemento y de todo lo que contiene, sin rehacer las cajas de lo que quede igual |
| `dom/encoding/textdecoder.rs` | +3 −2 | Acepta memoria compartida |
| `dom/encoding/textdecodercommon.rs` | +11 −8 | Acepta memoria compartida, que se copia porque otro hilo puede cambiarla |
| `dom/encoding/textdecoderstream.rs` | +3 −4 | Si la conversión falla, ya ha dejado puesta su excepción |
| `dom/encoding/textencoder.rs` | +10 −40 | Una cadena de Rust ya es UTF-8, así que los pasos 3 a 6 son copiar los caracteres enteros que caben |
| `dom/event/animationplaybackevent.rs` (nuevo) | +97 −0 | <https://drafts.csswg.org/web-animations-1/#animationplaybackevent> |
| `dom/event/event.rs` | +6 −0 | Un worklet no tiene origen de tiempos |
| `dom/event/inputevent.rs` | +24 −5 | Lo que se pega en una zona editable |
| `dom/event/mod.rs` | +1 −0 | Declara `animationplaybackevent` |
| `dom/event/mouseevent.rs` | +24 −0 | Cuánto se ha movido el ratón |
| `dom/event/wheelevent.rs` | +28 −0 | En las unidades antiguas una muesca de la rueda son 120, y al revés |
| `dom/eventsource.rs` | +2 −1 | Una conexión cortada es un error de red, pero aquí hay que volver a conectar |
| `dom/execcommand/commands/inserttext.rs` | +31 −3 | Parte un texto en trozos que se pueden escribir de una vez: palabras separadas por un solo espacio |
| `dom/execcommand/contenteditable/range.rs` | +25 −15 | Sin nada impuesto, se compara con lo que tiene el texto |
| `dom/execcommand/execcommands.rs` | +297 −90 | Cambio local de Oxido: las órdenes que hacen lo mismo que una tecla o que el menú: deshacer, |
| `dom/execcommand/history.rs` (nuevo) | +579 −0 | Deshacer y rehacer en lo que se edita con `contenteditable` |
| `dom/execcommand/mod.rs` | +1 −0 | Declara `history` |
| `dom/fetch/headers.rs` | +14 −0 | Las cabeceras de algo guardado en `caches` |
| `dom/fetch/request.rs` | +15 −1 | Una petición guardada en `caches` |
| `dom/fetch/response.rs` | +64 −1 | Una respuesta guardada en `caches` |
| `dom/globalscope/globalscope.rs` | +13 −2 | <https://wicg.github.io/scheduling-apis/#sec-patches-html-windoworworkerglobalscope> |
| `dom/html/document_metadata/htmllinkelement.rs` | +9 −0 | <https://html.spec.whatwg.org/multipage/#dom-link-sizes> |
| `dom/html/document_metadata/htmlstyleelement.rs` | +3 −0 | Dónde está la hoja, para `@scope` sin raíz |
| `dom/html/embedded_content/htmlcanvaselement.rs` | +52 −10 | Las pistas de `captureStream()` que siguen en marcha |
| `dom/html/embedded_content/htmliframeelement.rs` | +125 −28 | Lo mismo para `src`, con la dirección ya calculada |
| `dom/html/embedded_content/htmlimageelement.rs` | +101 −4 | Con `loading=lazy`, lo que se descargará cuando la imagen se acerque a la pantalla |
| `dom/html/embedded_content/htmlmediaelement.rs` | +379 −76 | La fuente por fragmentos conectada, si la hay |
| `dom/html/embedded_content/htmlvideoelement.rs` | +12 −0 | La imagen es la misma que el vídeo, pero encogida |
| `dom/html/embedded_content/media_elements/media_frame_renderer.rs` | +2 −1 | El vídeo no es transparente; así se dibuja más rápido |
| `dom/html/form_controls/htmlinputelement.rs` | +20 −3 | Avisa con `change` de lo que el usuario ha escrito, una sola vez, al salir del campo o al pulsar Intro |
| `dom/html/form_controls/htmlselectelement.rs` | +176 −13 | Medidas de los demás navegadores |
| `dom/html/form_controls/htmltextareaelement.rs` | +23 −2 | Avisa con `change` de lo que el usuario ha escrito, una sola vez, al salir del campo |
| `dom/html/form_controls/input_type/file_input_type.rs` | +5 −4 | En español |
| `dom/html/form_controls/input_type/range_input_type.rs` | +5 −1 | El tirador no se sale de la barra en los extremos |
| `dom/html/form_controls/input_type/text_input_widget.rs` | +6 −0 | El nodo con el texto que se ve |
| `dom/html/form_controls/mod.rs` | +1 −0 | Declara `text_history` |
| `dom/html/form_controls/text_control.rs` | +98 −3 | El usuario ha cambiado el texto sin escribir, al cortar o al pegar |
| `dom/html/form_controls/text_history.rs` (nuevo) | +165 −0 | Lo que hace falta para deshacer y rehacer en un campo de texto |
| `dom/html/form_controls/text_input.rs` | +256 −23 | Lo que se puede deshacer y rehacer |
| `dom/html/htmlelement.rs` | +16 −8 | Step 1 |
| `dom/html/interactive/htmldialogelement.rs` | +4 −4 | Step 1 |
| `dom/html/links/htmlhyperlinkelementutils.rs` | +5 −2 | Descargas (ver download.rs de servo-net) |
| `dom/html/links/relations.rs` | +80 −1 | Descargas (ver download.rs de servo-net) |
| `dom/indexeddb/idbcursor.rs` | +54 −23 | Pide solo los registros que necesita el siguiente paso |
| `dom/indexeddb/idbfactory.rs` | +12 −1 | Sin esto, el almacén solo sabe de las que están abiertas |
| `dom/indexeddb/idbindex.rs` | +157 −11 | Hasta `check_usable` |
| `dom/indexeddb/idbobjectstore.rs` | +100 −10 | Las claves de un valor en cada índice del almacén |
| `dom/indexeddb/idbrequest.rs` | +19 −1 | La ha hecho el motor; no hay a quién avisar con un evento |
| `dom/indexeddb/idbtransaction.rs` | +6 −0 | Ya no se puede deshacer, y acabar dos veces una transacción tumba la página |
| `dom/indexeddb/key.rs` | +91 −17 | También si es memoria compartida |
| `dom/intersectionobserver/intersectionobserver.rs` | +51 −15 | Carga ya todo lo que espera a estar cerca de la pantalla |
| `dom/mathml/mathmlelement.rs` | +2 −1 | Al enfocar se salta sin animación, como en los demás elementos |
| `dom/media/blobevent.rs` (nuevo) | +91 −0 | <https://w3c.github.io/mediacapture-record/#blobevent-section> |
| `dom/media/canvascapturemediastreamtrack.rs` (nuevo) | +135 −0 | <https://w3c.github.io/mediacapture-fromelement/#the-canvascapturemediastreamtrack> |
| `dom/media/mediacapabilities.rs` (nuevo) | +80 −0 | <https://w3c.github.io/media-capabilities/> |
| `dom/media/mediaencryptedevent.rs` (nuevo) | +115 −0 | <https://w3c.github.io/encrypted-media/#mediaencryptedevent> |
| `dom/media/mediakeymessageevent.rs` (nuevo) | +113 −0 | <https://w3c.github.io/encrypted-media/#mediakeymessageevent> |
| `dom/media/mediakeys.rs` (nuevo) | +133 −0 | <https://w3c.github.io/encrypted-media/#mediakeys-interface> |
| `dom/media/mediakeysession.rs` (nuevo) | +445 −0 | <https://w3c.github.io/encrypted-media/#mediakeysession-interface> |
| `dom/media/mediakeystatusmap.rs` (nuevo) | +126 −0 | <https://w3c.github.io/encrypted-media/#mediakeystatusmap-interface> |
| `dom/media/mediakeysystemaccess.rs` (nuevo) | +259 −0 | <https://w3c.github.io/encrypted-media/#mediakeysystemaccess-interface> |
| `dom/media/mediarecorder.rs` (nuevo) | +578 −0 | <https://w3c.github.io/mediacapture-record/> |
| `dom/media/mediasource.rs` (nuevo) | +384 −0 | <https://w3c.github.io/media-source/#mediasource> |
| `dom/media/mediastream.rs` | +58 −7 | [no_trace] |
| `dom/media/mediastreamtrack.rs` | +118 −4 | El identificador que ve la página |
| `dom/media/mod.rs` | +13 −0 | Declara `mediacapabilities`, `mediaencryptedevent`, `mediakeymessageevent`, `blobevent`, `canvascapturemediastreamtrack`, `mediakeys`, `mediakeysession`, `mediakeystatusmap`, `mediakeysystemaccess`, `mediarecorder`, `mediasource`, `sourcebuffer`, `sourcebufferlist` |
| `dom/media/sourcebuffer.rs` (nuevo) | +451 −0 | <https://w3c.github.io/media-source/#sourcebuffer> |
| `dom/media/sourcebufferlist.rs` (nuevo) | +88 −0 | <https://w3c.github.io/media-source/#sourcebufferlist> |
| `dom/mod.rs` | +3 −0 | Declara `scheduling`, `caret_text` |
| `dom/mutationobserver/mutationobserver.rs` | +6 −0 | Lo que cambia una orden de edición se apunta para deshacerlo |
| `dom/navigator/navigator.rs` | +39 −0 | Guarda el mando justo en ese sitio de la lista |
| `dom/node/customelementregistry.rs` | +13 −13 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `dom/node/layout_dom.rs` | +26 −1 | Cambio local de Oxido: como en los demás navegadores, solo la zona editable entera, no los |
| `dom/node/node.rs` | +92 −0 | Marca los elementos que dependen de un hijo añadido, o que se va a quitar, por un selector `:has()` |
| `dom/performance/performance.rs` | +11 −0 | Los tiempos de red no se guardan hasta acabar la carga, pero las páginas los usan desde sus primeros scripts |
| `dom/promise/promise.rs` | +37 −33 | Un fallo de Rust no puede atravesar C++; se aparta y se retoma al volver |
| `dom/range/caretposition.rs` (nuevo) | +212 −0 | La posición del texto que hay en un punto de la página |
| `dom/range/mod.rs` | +1 −0 | Declara `caretposition` |
| `dom/range/range.rs` | +80 −31 | Cada texto da los rectángulos de la parte elegida, y cada elemento elegido entero los suyos, salvo que ya lo esté su padre |
| `dom/raredata.rs` | +20 −0 | Las animaciones hechas con `animate()`, por orden, y lo que resulta de todas ellas en este momento |
| `dom/scheduling/mod.rs` (nuevo) | +12 −0 | Tareas con prioridad, <https://wicg.github.io/scheduling-apis/> |
| `dom/scheduling/scheduler.rs` (nuevo) | +468 −0 | Tareas con prioridad: <https://wicg.github.io/scheduling-apis/> |
| `dom/scheduling/schedulingstate.rs` (nuevo) | +112 −0 | La prioridad y la señal que hereda lo que sigue a una tarea |
| `dom/scheduling/taskcontroller.rs` (nuevo) | +56 −0 | <https://wicg.github.io/scheduling-apis/#sec-task-controller> |
| `dom/scheduling/taskprioritychangeevent.rs` (nuevo) | +87 −0 | <https://wicg.github.io/scheduling-apis/#sec-task-priority-change-event> |
| `dom/scheduling/tasksignal.rs` (nuevo) | +184 −0 | <https://wicg.github.io/scheduling-apis/#sec-task-signal> |
| `dom/selection.rs` | +252 −3 | La columna a la que vuelve el cursor al cruzar líneas más cortas |
| `dom/serviceworker/cache.rs` | +463 −198 | El original solo tenía `keys`, y siempre vacío |
| `dom/serviceworker/cachestorage.rs` | +242 −307 | `match` y `keys`, y cada pregunta al almacén va con su promesa |
| `dom/servoparser/mod.rs` | +4 −2 | Con la página cortada se enseña lo que ha llegado |
| `dom/shadowroot/shadowroot.rs` | +36 −1 | <https://w3c.github.io/pointerlock/#dom-documentorshadowroot-pointerlockelement> |
| `dom/stream/compressionstream.rs` | +2 −3 | Si la conversión falla, ya ha dejado puesta su excepción |
| `dom/stream/decompressionstream.rs` | +2 −3 | Si la conversión falla, ya ha dejado puesta su excepción |
| `dom/svg/mod.rs` | +1 −0 | Declara `serializador` |
| `dom/svg/serializador.rs` (nuevo) | +551 −0 | (RustNav) |
| `dom/svg/svgelement.rs` | +77 −4 | Atributos de SVG que equivalen a una propiedad de CSS y que el motor no tenía en cuenta |
| `dom/svg/svgsvgelement.rs` | +143 −112 | Ya está anotado para volver a prepararse |
| `dom/testing/servotestutils.rs` | +4 −0 | Sin más detalle |
| `dom/timeranges.rs` | +7 −0 | `TimeRanges` solo puede dar números finitos a la página, y el reproductor contesta «infinito» o `NaN` en los directos |
| `dom/url/url.rs` | +25 −5 | Ver mediasource.rs |
| `dom/userscripts.rs` | +5 −0 | La página vacía con la que nace un marco casi nunca se usa, y las webs crean muchos |
| `dom/wakelock/wakelock.rs` | +65 −27 | Para soltarlos al ocultar la página y avisar a quien los tiene |
| `dom/wakelock/wakelocksentinel.rs` | +33 −3 | `release()` y su aviso, que faltaban |
| `dom/webgl/extensions/ext/exttexturefilteranisotropic.rs` | +2 −2 | La especificación también la ofrece en WebGL 2 |
| `dom/webgl/extensions/ext/mod.rs` | +2 −0 | Declara `webglcompressedtextures3tcsrgb`, `webgldebugshaders` |
| `dom/webgl/extensions/ext/webglcompressedtextures3tc.rs` | +3 −2 | También existe en WebGL 2, y hay juegos que miran la lista |
| `dom/webgl/extensions/ext/webglcompressedtextures3tcsrgb.rs` (nuevo) | +86 −0 | ANGLE reparte estos formatos en extensiones con nombres distintos según la versión |
| `dom/webgl/extensions/ext/webgldebugshaders.rs` (nuevo) | +60 −0 | Extensión WEBGL_debug_shaders |
| `dom/webgl/extensions/extensions.rs` | +3 −0 | Extensiones que piden los juegos |
| `dom/webgl/validations/tex_image_3d.rs` | +5 −4 | Memoria compartida y `Uint8ClampedArray` |
| `dom/webgl/vertexarrayobject.rs` | +3 −1 | Solo lo exige ANGLE_instanced_arrays, no WebGL 2 |
| `dom/webgl/webgl2renderingcontext.rs` | +954 −273 | Se comparaba cada bloque con los búferes de todos los demás, y el tamaño del trozo enlazado se tomaba por su final |
| `dom/webgl/webglprogram.rs` | +19 −5 | El punto de enlace de cada bloque |
| `dom/webgl/webglrenderingcontext.rs` | +232 −204 | Sin opciones de lectura devuelve justo lo que ocupa la imagen, o todo lo que haya si no llega |
| `dom/webgl/webglshader.rs` | +11 −0 | Para `WEBGL_debug_shaders` |
| `dom/webgl/webgltexture.rs` | +5 −0 | FloorLog2(largest) + 1 |
| `dom/webgl/webglvertexarrayobject.rs` | +3 −2 | Cada versión comprueba los atributos a su manera |
| `dom/webgl/webglvertexarrayobjectoes.rs` | +3 −2 | Cada versión comprueba los atributos a su manera |
| `dom/window/history.rs` | +121 −54 | Lo que piden las entradas de esta página al volver a ellas |
| `dom/window/idledeadline.rs` (nuevo) | +138 −0 | <https://w3c.github.io/requestidlecallback/> |
| `dom/window/mod.rs` | +3 −0 | Declara `idledeadline`, `printing`, `scroll_snap` |
| `dom/window/printing.rs` (nuevo) | +272 −0 | <https://html.spec.whatwg.org/multipage/#printing> |
| `dom/window/scroll_snap.rs` (nuevo) | +789 −0 | <https://drafts.csswg.org/css-scroll-snap-1/> |
| `dom/window/scrolling_box.rs` | +53 −19 | Un elemento que solo se ve en parte se acaba de mostrar por el lado más cercano |
| `dom/window/window.rs` | +401 −23 | Ver printing.rs |
| `dom/window/windowproxy.rs` | +9 −5 | La ventana vive en otro hilo y solo se conocen los nombres de los marcos que están en este, que son justo los del mismo origen que quien pregunta |
| `dom/workers/dedicatedworkerglobalscope.rs` | +36 −5 | Limpia al terminar el worker, también si ha fallado, igual que hace `SharedWorker` |
| `dom/workers/workerglobalscope.rs` | +8 −4 | Tareas con prioridad |
| `dom/worklet/paintworkletglobalscope.rs` | +5 −0 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `dom/worklet/worklet.rs` | +156 −17 | Una página que ya no está no carga nada |
| `dom/worklet/workletglobalscope.rs` | +41 −3 | Create a new stack-allocated `WorkletGlobalScope` |
| `dom/xmlhttprequest/xmlhttprequest.rs` | +3 −1 | La respuesta pasa a ser un error de red, sin cuerpo |
| `event_loop/script_thread.rs` | +157 −8 | Última vez que una página cambió algo en pantalla |
| `event_loop/svg_font.rs` | +33 −42 | Cada dibujo tiene su propia base de fuentes, así que no se puede recordar el identificador de una para la siguiente: el texto desaparecía a partir del segundo dibujo |
| `event_loop/timers.rs` | +110 −15 | El número que ve la página con `requestIdleCallback` |
| `fetch/fetch.rs` | +2 −1 | Una respuesta cortada también falla al leerla |
| `layout_dom/servo_dangerous_style_element.rs` | +88 −15 | Apunta el tamaño de un contenedor y devuelve el que tenía |
| `layout_dom/servo_dangerous_style_shadow_root.rs` | +6 −0 | Ver `ServoStylesheetInDocument::implicit_scope_root` |
| `layout_dom/servo_layout_node.rs` | +24 −0 | La dirección con la que se vuelve a crear este nodo con `new` |
| `messaging.rs` | +22 −0 | La impresión |
| `navigation.rs` | +34 −6 | Lo que concede a este marco la página que lo contiene |
| `runtime/job_queue.rs` | +102 −14 | <https://wicg.github.io/scheduling-apis/#sec-patches-html-hostmakejobcallback> |
| `runtime/script_runtime.rs` | +140 −132 | Un fallo de Rust no puede atravesar C++; se aparta y se retoma al volver |
| `scripting/module_loading.rs` | +68 −59 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `scripting/script_execution.rs` | +5 −2 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `scripting/script_module.rs` | +136 −128 | Un fallo de Rust no puede atravesar C++; se aparta y se retoma al volver |
| `tasks/task_manager.rs` | +2 −0 | La cola de `scheduler.postTask` |
| `tasks/task_source.rs` | +3 −0 | <https://wicg.github.io/scheduling-apis/#posted-task-task-source> |

## servo-script-bindings

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `buffer_source.rs` | +318 −6 | Si `object` es un `SharedArrayBuffer` o una vista de uno |
| `build.rs` | +5 −0 | El de `.cargo/config.toml`, si está puesto |
| `codegen/Bindings.conf` | +122 −12 | Tareas con prioridad |
| `codegen/codegen.py` | +37 −14 | Sin [AllowShared], la memoria compartida es siempre un TypeError, también en las uniones (https://webidl.spec.whatwg.org/#es-buffer-source-types) |
| `interface.rs` | +4 −1 | Hay juegos que usan operaciones atómicas aunque tengan un solo hilo |
| `webidls/Animatable.webidl` | +4 −2 | Animaciones desde JavaScript |
| `webidls/Animation.webidl` | +30 −23 | Estaba casi todo sin hacer |
| `webidls/AnimationPlaybackEvent.webidl` (nuevo) | +18 −0 | Https://drafts.csswg.org/web-animations-1/#animationplaybackevent |
| `webidls/AudioParamMap.webidl` (nuevo) | +11 −0 | Https://webaudio.github.io/web-audio-api/#audioparammap |
| `webidls/AudioWorklet.webidl` (nuevo) | +10 −0 | Https://webaudio.github.io/web-audio-api/#audioworklet |
| `webidls/AudioWorkletGlobalScope.webidl` (nuevo) | +24 −0 | Https://webaudio.github.io/web-audio-api/#audioworkletglobalscope |
| `webidls/AudioWorkletNode.webidl` (nuevo) | +22 −0 | Https://webaudio.github.io/web-audio-api/#audioworkletnode |
| `webidls/AudioWorkletProcessor.webidl` (nuevo) | +12 −0 | Https://webaudio.github.io/web-audio-api/#audioworkletprocessor |
| `webidls/BaseAudioContext.webidl` | +5 −2 | ScriptProcessorNode createScriptProcessor(optional unsigned long bufferSize = 0, |
| `webidls/BlobEvent.webidl` (nuevo) | +20 −0 | Https://w3c.github.io/mediacapture-record/#blobevent-section |
| `webidls/BufferSource.webidl` | +4 −0 | Aquí [AllowShared] ArrayBuffer acepta también un SharedArrayBuffer |
| `webidls/CSSAnimation.webidl` (nuevo) | +10 −0 | Https://drafts.csswg.org/css-animations-2/#the-CSSAnimation-interface |
| `webidls/CSSContainerRule.webidl` (nuevo) | +12 −0 | Https://drafts.csswg.org/css-conditional-5/#the-csscontainerrule-interface |
| `webidls/CSSCounterStyleRule.webidl` (nuevo) | +11 −0 | Reglas `@counter-style` desde JavaScript, solo el nombre |
| `webidls/CSSImportRule.webidl` | +5 −3 | La hoja importada, sus medios y su condición |
| `webidls/CSSScopeRule.webidl` (nuevo) | +12 −0 | Archivo nuevo, para la regla `@scope` |
| `webidls/CSSStartingStyleRule.webidl` (nuevo) | +10 −0 | Archivo nuevo, para la regla `@starting-style` |
| `webidls/CSSStyleSheet.webidl` | +2 −1 | La regla `@import` que trae la hoja |
| `webidls/CSSTransition.webidl` (nuevo) | +10 −0 | Https://drafts.csswg.org/css-transitions-2/#the-CSSTransition-interface |
| `webidls/Cache.webidl` | +11 −1 | La interfaz entera, y con la preferencia del almacenamiento en vez de la de los service workers, porque las páginas la usan sin ellos |
| `webidls/CacheStorage.webidl` | +9 −1 | `match`, `keys` y otra preferencia, como en Cache.webidl |
| `webidls/CanvasCaptureMediaStreamTrack.webidl` (nuevo) | +13 −0 | Https://w3c.github.io/mediacapture-fromelement/#the-canvascapturemediastreamtrack |
| `webidls/CanvasRenderingContext2D.webidl` | +19 −4 | Lo que faltaba del lienzo 2D |
| `webidls/CaretPosition.webidl` (nuevo) | +23 −0 | Https://drafts.csswg.org/cssom-view/#caretposition |
| `webidls/Clipboard.webidl` | +2 −1 | Copiar con más de un formato |
| `webidls/Document.webidl` | +8 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-document-interface |
| `webidls/DocumentOrShadowRoot.webidl` | +11 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-documentorshadowroot-mixin |
| `webidls/DynamicsCompressorNode.webidl` (nuevo) | +29 −0 | Sin más detalle |
| `webidls/Element.webidl` | +9 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-element-interface |
| `webidls/HTMLCanvasElement.webidl` | +2 −1 | Puede fallar |
| `webidls/HTMLIFrameElement.webidl` | +8 −9 | Allow, align, scrolling, marginHeight y marginWidth |
| `webidls/HTMLImageElement.webidl` | +3 −0 | Imágenes que esperan a estar cerca de la pantalla |
| `webidls/HTMLLinkElement.webidl` | +2 −1 | also has obsolete members |
| `webidls/HTMLMediaElement.webidl` | +10 −1 | Https://w3c.github.io/encrypted-media/#htmlmediaelement-extensions |
| `webidls/History.webidl` | +4 −3 | `history.scrollRestoration` |
| `webidls/IDBIndex.webidl` | +8 −7 | Hasta `count` |
| `webidls/IdleDeadline.webidl` (nuevo) | +22 −0 | Https://w3c.github.io/requestidlecallback/ |
| `webidls/KeyframeEffect.webidl` | +6 −5 | Animaciones desde JavaScript |
| `webidls/MediaCapabilities.webidl` (nuevo) | +43 −0 | Https://w3c.github.io/media-capabilities/ |
| `webidls/MediaEncryptedEvent.webidl` (nuevo) | +19 −0 | Https://w3c.github.io/encrypted-media/#mediaencryptedevent |
| `webidls/MediaKeyMessageEvent.webidl` (nuevo) | +26 −0 | Https://w3c.github.io/encrypted-media/#mediakeymessageevent |
| `webidls/MediaKeySession.webidl` (nuevo) | +30 −0 | Https://w3c.github.io/encrypted-media/#mediakeysession-interface |
| `webidls/MediaKeyStatusMap.webidl` (nuevo) | +26 −0 | Https://w3c.github.io/encrypted-media/#mediakeystatusmap-interface |
| `webidls/MediaKeySystemAccess.webidl` (nuevo) | +37 −0 | Https://w3c.github.io/encrypted-media/#mediakeysystemaccess-interface |
| `webidls/MediaKeys.webidl` (nuevo) | +15 −0 | Https://w3c.github.io/encrypted-media/#mediakeys-interface |
| `webidls/MediaRecorder.webidl` (nuevo) | +51 −0 | Https://w3c.github.io/mediacapture-record/#mediarecorder-api |
| `webidls/MediaSource.webidl` (nuevo) | +33 −0 | Https://w3c.github.io/media-source/#mediasource |
| `webidls/MediaStream.webidl` | +6 −4 | Cambio local de Oxido |
| `webidls/MediaStreamTrack.webidl` | +15 −8 | Hasta `onended`, y `stop()` |
| `webidls/MessageEvent.webidl` | +2 −1 | También en los procesadores de sonido |
| `webidls/MessagePort.webidl` | +2 −1 | También en los procesadores de sonido |
| `webidls/MouseEvent.webidl` | +5 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-mouseevent-interface |
| `webidls/Scheduler.webidl` (nuevo) | +36 −0 | Https://wicg.github.io/scheduling-apis/ |
| `webidls/Selection.webidl` | +6 −0 | Sin más detalle |
| `webidls/SourceBuffer.webidl` (nuevo) | +29 −0 | Https://w3c.github.io/media-source/#sourcebuffer |
| `webidls/SourceBufferList.webidl` (nuevo) | +15 −0 | Https://w3c.github.io/media-source/#sourcebufferlist |
| `webidls/StyleSheet.webidl` | +2 −1 | La hoja que importa a esta |
| `webidls/TaskController.webidl` (nuevo) | +16 −0 | Https://wicg.github.io/scheduling-apis/#sec-task-controller |
| `webidls/TaskPriorityChangeEvent.webidl` (nuevo) | +16 −0 | Https://wicg.github.io/scheduling-apis/#sec-task-priority-change-event |
| `webidls/TaskSignal.webidl` (nuevo) | +18 −0 | Https://wicg.github.io/scheduling-apis/#sec-task-signal |
| `webidls/TextDecoder.webidl` | +2 −1 | Acepta memoria compartida |
| `webidls/URL.webidl` | +2 −1 | Vídeo por fragmentos |
| `webidls/WEBGLCompressedTextureS3TCsRGB.webidl` (nuevo) | +20 −0 | Sin más detalle |
| `webidls/WEBGLDebugShaders.webidl` (nuevo) | +16 −0 | Sin más detalle |
| `webidls/WakeLock.webidl` | +3 −2 | Lo que faltaba de la norma |
| `webidls/WaveShaperNode.webidl` (nuevo) | +28 −0 | Sin más detalle |
| `webidls/WebGL2RenderingContext.webidl` | +56 −53 | Lo que sigue sobre texturas 3D |
| `webidls/WebGLRenderingContext.webidl` | +13 −11 | OffscreenCanvas |
| `webidls/WheelEvent.webidl` | +4 −0 | No es estándar, pero lo tienen todos y muchos juegos lo usan |
| `webidls/Window.webidl` | +2 −1 | Imprimir |
| `webidls/WindowOrWorkerGlobalScope.webidl` | +2 −1 | `caches` sin service workers (ver Cache.webidl) |
| `webidls/Worklet.webidl` | +3 −2 | Sin preferencia, porque lo necesita AudioWorklet, y con las credenciales de la norma |
| `webidls/WorkletGlobalScope.webidl` | +2 −1 | Sin preferencia, porque lo necesita AudioWorklet |

## servo-script-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `lib.rs` | +25 −1 | Lo que concede a este marco la página que lo contiene |

## servo-storage

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `Cargo.toml` | +5 −10 | Sin las dependencias de tests/ (servo-profile y servo-default-resources), que impiden ejecutar desde aquí las pruebas de la propia librería: cargo test -p servo-storage --lib |
| `cache_storage.rs` | +642 −291 | El original solo recordaba los nombres, y en memoria |
| `client_storage.rs` | +46 −1 | Cambio local de Oxido |
| `indexeddb/engines/sqlite.rs` | +151 −22 | El registro y sus índices se guardan juntos o no se guardan |
| `indexeddb/engines/sqlite/indices.rs` (nuevo) | +324 −0 | Los datos de los índices |
| `indexeddb/mod.rs` | +88 −63 | Si la base de datos existe, aunque nadie la haya abierto desde que arrancó el navegador |

## servo-storage-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `Cargo.toml` | +4 −0 | Avisa si no se pueden listar los datos de las webs |
| `cache_storage.rs` | +101 −18 | Como todo lo que sigue: el almacén guarda respuestas de verdad |
| `client_storage.rs` | +37 −0 | Los nombres que hay en la botella, por orden de creación |
| `indexeddb.rs` | +61 −0 | Los registros que ya había repiten una clave de un índice único |
| `lib.rs` | +63 −5 | Las bases de datos (IndexedDB y `caches`) de todas las webs |

## servo-wakelock

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `lib.rs` | +31 −7 | En Windows la pantalla se queda encendida de verdad |

## servo-webgl

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `webgl_thread.rs` | +209 −0 | Hasta `CopyTexSubImage3D` |

## stylo

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `device/servo.rs` | +4 −3 | Los colores de sistema que fijan CSS Color 4 y los demás navegadores |
| `dom.rs` | +9 −0 | Si la página anima esa propiedad con `animate()`, o ha dejado de hacerlo en este cambio de estilo |
| `matching.rs` | +64 −18 | Lo que dice `@starting-style`, cuando el elemento acaba de aparecer |
| `properties/longhands.toml` | +40 −62 | También en Servo, para `display: -webkit-box` |
| `properties/properties.mako.rs` | +34 −0 | Ver `ServoRestyleDamage::COMPOSITED` |
| `properties/shorthands.rs` | +1 −1 | También en Servo |
| `properties/shorthands.toml` | +2 −11 | Propiedades abreviadas que en Servo estaban apagadas |
| `servo/animation.rs` | +336 −33 | El tiempo que la página le ha puesto a una animación CSS con la API Web Animations (`pause()`, `currentTime`…), en segundos |
| `servo/media_features.rs` | +207 −1 | Características de la pantalla que no cambian en un navegador de escritorio |
| `servo/restyle_damage.rs` | +28 −2 | Solo ha cambiado el valor de `transform` (y los que hacen lo mismo) o de `opacity` |
| `servo/selector_parser.rs` | +7 −3 | Los nombres que usan las páginas para rediseñar controles |
| `style_adjuster.rs` | +257 −0 | `-webkit-box` es la versión antigua de flexbox |
| `style_resolver.rs` | +24 −0 | Lo mismo para `::before` y `::after` |
| `stylesheets/import_rule.rs` | +24 −2 | Las condiciones de `media`, que hacen falta antes de que la hoja llegue |
| `stylesheets/rule_parser.rs` | +2 −2 | También en Servo |
| `stylesheets/stylesheet.rs` | +11 −6 | El elemento al que se limita un `@scope` sin selector |
| `url/servo.rs` | +8 −0 | La dirección como está escrita en la hoja de estilo |
| `values/specified/box.rs` | +32 −4 | Los estados de casillas y botones redondos, que solo usa la hoja de estilos del navegador para decir cómo dibujarlos |
| `values/specified/length.rs` | +10 −8 | Con las medidas de Arial, que es la letra de los campos de texto y la que da el ancho que tienen en los demás navegadores |

## stylo_atoms

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `static_atoms.txt` | +14 −0 | Nombres que usan las condiciones de `@media` |
