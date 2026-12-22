# Cambios locales en librerías ajenas

Generado con `python pruebas/parches.py`; no se edita a mano. Un archivo puede tener varios
cambios: aquí sale el primero y los demás están en el código, con «Cambio local de Oxido».

Archivos sin explicar: 69 (muchos solo declaran un módulo o siguen un cambio de otro).

| Librería | Versión | Archivos | Líneas |
|---|---|---|---|
| [mozangle](#mozangle) | 0.7.1 | 1 | +17 −2 |
| [servo-canvas](#servo-canvas) | 0.9.0 | 8 | +1036 −381 |
| [servo-canvas-traits](#servo-canvas-traits) | 0.9.0 | 2 | +215 −7 |
| [servo-constellation](#servo-constellation) | 0.9.0 | 1 | +78 −16 |
| [servo-default-resources](#servo-default-resources) | 0.9.0 | 3 | +19 −9 |
| [servo-fonts](#servo-fonts) | 0.9.0 | 5 | +180 −23 |
| [servo-layout](#servo-layout) | 0.9.0 | 35 | +5325 −654 |
| [servo-layout-api](#servo-layout-api) | 0.9.0 | 1 | +10 −0 |
| [servo-media-audio](#servo-media-audio) | 0.9.0 | 13 | +433 −23 |
| [servo-net](#servo-net) | 0.9.0 | 7 | +566 −81 |
| [servo-net-traits](#servo-net-traits) | 0.9.0 | 2 | +11 −0 |
| [servo-script](#servo-script) | 0.9.0 | 145 | +13235 −2053 |
| [servo-script-bindings](#servo-script-bindings) | 0.9.0 | 44 | +998 −141 |
| [servo-storage](#servo-storage) | 0.9.0 | 3 | +490 −22 |
| [servo-storage-traits](#servo-storage-traits) | 0.9.0 | 1 | +59 −0 |
| [servo-wakelock](#servo-wakelock) | 0.9.0 | 1 | +31 −7 |
| [servo-webgl](#servo-webgl) | 0.9.0 | 1 | +160 −0 |
| [stylo](#stylo) | 0.25.0 | 14 | +900 −133 |
| [stylo_atoms](#stylo_atoms) | 0.25.0 | 1 | +13 −0 |

## mozangle

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `gfx/angle/checkout/src/libANGLE/renderer/d3d/d3d11/win32/NativeWindow11Win32.cpp` | +17 −2 | En algunos equipos el modelo clasico (bitblt) deja la ventana en blanco |

## servo-canvas

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `backend.rs` | +33 −9 | Cambio local de Oxido: pinta la silueta de `surface` desenfocada y del color de la sombra, |
| `canvas_data.rs` | +290 −269 | A partir de aquí una sombra ya no se distingue de otra más difusa, pero cada vez ocupa más |
| `canvas_paint_thread.rs` | +3 −1 | **sin explicar** |
| `filters.rs` (nuevo) | +300 −0 | Los filtros de `filter` en el lienzo 2D |
| `lib.rs` | +1 −0 | **sin explicar** |
| `peniko_conversions.rs` | +28 −2 | Los colores intermedios se calculan sin premultiplicar |
| `vello_backend.rs` | +22 −18 | **sin explicar** |
| `vello_cpu_backend.rs` | +359 −82 | Un patrón tiene su propia transformación, que hay que deshacer después |

## servo-canvas-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `canvas.rs` | +139 −6 | El camino que se traza |
| `webgl.rs` | +76 −1 | Hasta `CopyTexSubImage3D` |

## servo-constellation

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `constellation.rs` | +78 −16 | Por página, para soltar los de una que se cierra o falla |

## servo-default-resources

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `resources/badcert.html` | +8 −5 | **sin explicar** |
| `resources/crash.html` | +4 −2 | **sin explicar** |
| `resources/neterror.html` | +7 −2 | **sin explicar** |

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
| `context.rs` | +30 −1 | Se activa al ver una caja con `scroll-snap-type` |
| `counter_representation.rs` (nuevo) | +530 −0 | Cómo se escribe el valor de un contador en cada estilo, tanto en los que trae el navegador como en los que define la página con `@counter-style` |
| `counters.rs` (nuevo) | +414 −0 | Contadores de CSS, numeración de listas y comillas anidadas |
| `display_list/background.rs` | +50 −11 | Si la capa solo se ve a través del texto (`background-clip: text`) |
| `display_list/gradient.rs` | +133 −25 | La geometría y los colores de un degradado, sin pasar por WebRender |
| `display_list/mask.rs` (nuevo) | +1464 −0 | `mask-image`, `clip-path` con `polygon()` o `path()` y `background-clip: text` |
| `display_list/mod.rs` | +160 −10 | Las máscaras dibujadas y lo necesario para crear más |
| `display_list/native_control.rs` (nuevo) | +262 −0 | Dibujo de los controles de formulario que la página no ha rediseñado |
| `display_list/paint_traversal.rs` | +13 −1 | El fondo que rellena el texto, con `background-clip: text` |
| `display_list/stacking_context.rs` | +16 −1 | El fondo que rellena el texto, con `background-clip: text` |
| `dom_traversal.rs` | +69 −11 | Una imagen rota con texto alternativo se comporta como ese texto, con el icono delante |
| `flexbox/layout.rs` | +32 −190 | La línea base se midió con los márgenes `auto` a cero |
| `flow/columns.rs` (nuevo) | +518 −0 | Contenido en varias columnas (`column-count` y `column-width`) |
| `flow/inline/ellipsis.rs` (nuevo) | +341 −0 | `text-overflow: ellipsis` y `-webkit-line-clamp` |
| `flow/inline/inline_box.rs` | +1 −8 | **sin explicar** |
| `flow/inline/line.rs` | +6 −3 | Sin el hueco entre líneas, como en los demás navegadores |
| `flow/inline/mod.rs` | +131 −12 | `text-overflow: ellipsis` |
| `flow/inline/text_run.rs` | +30 −2 | `overflow-wrap` y `word-break: break-word` |
| `flow/mod.rs` | +88 −8 | La separación entre la viñeta y el texto |
| `formatting_contexts.rs` | +27 −2 | Una celda sigue siendo una celda al cambiar su contenido |
| `fragment_tree/base_fragment.rs` | +20 −1 | Cuánto lo ha movido y acortado el reparto en columnas |
| `fragment_tree/box_fragment.rs` | +16 −1 | Los campos de texto y los botones se apoyan en su texto aunque recorten lo que no cabe, como en los demás navegadores |
| `fragment_tree/fragment.rs` | +3 −0 | La parte que no se pinta por `text-overflow` o `line-clamp` |
| `has_invalidation.rs` (nuevo) | +280 −0 | Qué elementos hay que volver a calcular por `:has()` y por `:nth-child(… of …)` cuando cambia otra parte del documento |
| `layout_box_base.rs` | +12 −1 | El ancho de un contenedor no puede depender de lo que hay dentro |
| `layout_impl.rs` | +230 −19 | Alguna caja ha tenido `scroll-snap-type` |
| `lib.rs` | +4 −0 | **sin explicar** |
| `lists.rs` | +23 −80 | El valor real de la lista y los estilos de la página |
| `query.rs` | +41 −5 | Un elemento inline no tiene zona de desplazamiento |
| `replaced.rs` | +32 −0 | El icono que acompaña al texto de una imagen rota |
| `sizing.rs` | +1 −0 | **sin explicar** |
| `style_ext.rs` | +57 −4 | El ancho no depende del contenido, por `container-type` |
| `stylesheets/servo.css` | +201 −256 | Medidas, colores y tipo de letra de los controles iguales a los de los navegadores más usados, porque las páginas cuentan con ellos |
| `stylesheets/user-agent.css` | +1 −0 | **sin explicar** |
| `traversal.rs` | +89 −2 | Se ha visto algún elemento con `container-type` |

## servo-layout-api

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `lib.rs` | +10 −0 | Si alguna caja ha tenido `scroll-snap-type` |

## servo-media-audio

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `analyser_node.rs` | +6 −2 | La última posición es la muestra más reciente, no la anterior |
| `audio_node.rs` | +7 −1 | Ya ha sonado entero y no puede volver a hacerlo |
| `block.rs` | +6 −4 | Un bloque en silencio no tiene datos, y leerlo tumbaba el hilo de sonido (y con él todo el audio de la página) |
| `buffer_source_node.rs` | +5 −0 | https://webaudio.github.io/web-audio-api/#looping-AudioBufferSourceNode |
| `compressor_node.rs` (nuevo) | +201 −0 | Servo no trae este nodo, y casi todos los juegos lo ponen al final para que no sature el sonido |
| `constant_source_node.rs` | +5 −0 | Sin más detalle |
| `context.rs` | +22 −0 | Avisa de que la página ha soltado el nodo, para poder liberarlo |
| `graph.rs` | +138 −6 | Hasta el final de la estructura: Servo no libera ningún nodo y busca ciclos en cada bloque, así que un juego iba más lento con cada sonido |
| `lib.rs` | +1 −0 | **sin explicar** |
| `oscillator_node.rs` | +5 −0 | Sin más detalle |
| `param.rs` | +6 −0 | Los de DynamicsCompressorNode |
| `render_thread.rs` | +16 −7 | La página ya no tiene este nodo (ver `AudioGraph::release`) |
| `wave_shaper_node.rs` | +15 −3 | Cambio local de Oxido: con cuántos canales se crearon `upsampler` y `downsampler` |

## servo-net

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `Cargo.toml` | +3 −0 | **sin explicar** |
| `decoder.rs` | +35 −9 | Sin longitud ni trozos, el cuerpo acaba al cerrarse la conexión |
| `fetch/methods.rs` | +41 −6 | Solo una página local, o quien usa el navegador, puede abrir archivos del equipo |
| `hsts.rs` | +15 −4 | `exempt` dice qué sitios ha aceptado el usuario sin cifrar |
| `http_cache.rs` | +4 −1 | Una descarga cortada deja un error de red y la copia marcada; quien la esperaba tiene que pedirla otra vez |
| `http_loader.rs` | +40 −6 | Lo guardado puede estar aún bajando (por ejemplo, si lo pidió el adelanto de scripts) |
| `image_cache.rs` | +428 −55 | Memoria para los dibujos vectoriales que usan los lienzos |

## servo-net-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `image_cache.rs` | +8 −0 | Los píxeles de un dibujo vectorial, pintado en el momento |
| `lib.rs` | +3 −0 | La conexión se cortó antes de recibir el cuerpo entero |

## servo-script

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `Cargo.toml` | +11 −0 | Medidas de los trazos SVG (ya la usaba el motor) |
| `css/stylesheet_loader.rs` | +2 −1 | Una hoja a medias tampoco vale |
| `dom/abort/abortcontroller.rs` | +1 −1 | **sin explicar** |
| `dom/abort/abortsignal.rs` | +91 −11 | <https://wicg.github.io/scheduling-apis/#task-handle-abort-steps> |
| `dom/animations/animation.rs` | +934 −30 | El motor traía solo el esqueleto (`animate()` no animaba nada y faltaban `play`, `pause`, `cancel`…) |
| `dom/animations/animationeffect.rs` | +197 −26 | La animación que usa este efecto |
| `dom/animations/cssanimation.rs` (nuevo) | +44 −0 | <https://drafts.csswg.org/css-animations-2/#the-CSSAnimation-interface> |
| `dom/animations/csstransition.rs` (nuevo) | +44 −0 | <https://drafts.csswg.org/css-transitions-2/#the-CSSTransition-interface> |
| `dom/animations/keyframeeffect.rs` | +641 −85 | Los fotogramas clave ya convertidos en valores que se pueden interpolar |
| `dom/animations/mod.rs` | +2 −0 | **sin explicar** |
| `dom/audio/audiocontext.rs` | +9 −1 | Como en los demás navegadores, nada suena hasta que el usuario toca la página (ver también `AudioScheduledSourceNode::Start`) |
| `dom/audio/audionode.rs` | +13 −0 | Al desaparecer, avisa al hilo del sonido de que puede liberar el nodo |
| `dom/audio/audioscheduledsourcenode.rs` | +3 −0 | Sin más detalle |
| `dom/audio/baseaudiocontext.rs` | +57 −0 | Se pondrá en marcha cuando el usuario toque la página |
| `dom/audio/dynamicscompressornode.rs` (nuevo) | +149 −0 | Ver `compressor_node.rs` en servo-media-audio |
| `dom/audio/mod.rs` | +2 −0 | **sin explicar** |
| `dom/audio/waveshapernode.rs` (nuevo) | +159 −0 | Servo ya tiene el nodo por dentro, pero no se lo ofrece a la página |
| `dom/bindings/function.rs` | +2 −1 | Un fallo no puede atravesar el motor de JavaScript |
| `dom/bindings/mod.rs` | +5 −2 | **sin explicar** |
| `dom/bindings/panic.rs` (nuevo) | +19 −0 | Para las funciones a las que llama directamente el motor de JavaScript |
| `dom/bindings/structuredclone.rs` | +112 −101 | **sin explicar** |
| `dom/canvas/2d/canvas_state.rs` | +725 −193 | Cantidad y unidad de `letterSpacing` y `wordSpacing` |
| `dom/canvas/2d/canvasgradient.rs` | +8 −1 | **sin explicar** |
| `dom/canvas/2d/canvasrenderingcontext2d.rs` | +114 −2 | **sin explicar** |
| `dom/canvas/2d/offscreencanvasrenderingcontext2d.rs` | +114 −2 | **sin explicar** |
| `dom/canvas/2d/paintrenderingcontext2d.rs` | +33 −1 | **sin explicar** |
| `dom/clipboard/clipboard.rs` | +88 −3 | Leer el portapapeles exige preguntar a la persona, y el motor no tiene ese permiso |
| `dom/clipboard/clipboarditem.rs` | +11 −0 | Lo que haya con este tipo, para `Clipboard.write()` |
| `dom/css/css.rs` | +10 −2 | Cambia lo que vale esa variable en los estilos ya hechos |
| `dom/css/cssconditionrule.rs` | +3 −0 | **sin explicar** |
| `dom/css/csscontainerrule.rs` (nuevo) | +114 −0 | **sin explicar** |
| `dom/css/csscounterstylerule.rs` (nuevo) | +81 −0 | Las reglas `@counter-style`, y cualquier otra que aún no tenga su propia clase, para que una página pueda recorrer sus hojas de estilo sin que falle |
| `dom/css/cssrule.rs` | +31 −25 | Ninguna regla puede hacer fallar a la página |
| `dom/css/fontface.rs` | +31 −10 | Lo que la regla no dice vale su valor inicial, no texto vacío |
| `dom/css/fontfaceset.rs` | +55 −2 | Ver `ScriptThread::anunciar_letras_cargadas` |
| `dom/css/mod.rs` | +2 −0 | **sin explicar** |
| `dom/document/animation_manager.rs` | +499 −11 | Las animaciones hechas con `animate()` que están en marcha |
| `dom/document/document.rs` | +265 −46 | Un desplazamiento suave en marcha |
| `dom/document/document_event_handler.rs` | +148 −8 | El elemento que ha capturado el ratón, y con qué permiso (ver el módulo `puntero`) |
| `dom/document/document_overlay_handler.rs` | +10 −7 | La lista se corta en las páginas de otro sitio, que se avisan aparte |
| `dom/document/documentorshadowroot.rs` | +22 −2 | Las animaciones de todo lo que hay bajo `root` |
| `dom/document/fullscreen_frames.rs` (nuevo) | +321 −0 | Pantalla completa en marcos de otro sitio |
| `dom/document/mod.rs` | +2 −1 | **sin explicar** |
| `dom/element/element.rs` | +375 −108 | `scroll-margin` deja sitio alrededor del elemento |
| `dom/encoding/textdecoder.rs` | +2 −2 | **sin explicar** |
| `dom/encoding/textdecodercommon.rs` | +10 −8 | **sin explicar** |
| `dom/encoding/textdecoderstream.rs` | +3 −4 | Si la conversión falla, ya ha dejado puesta su excepción |
| `dom/encoding/textencoder.rs` | +10 −40 | Una cadena de Rust ya es UTF-8, así que los pasos 3 a 6 son copiar los caracteres enteros que caben |
| `dom/event/animationplaybackevent.rs` (nuevo) | +97 −0 | <https://drafts.csswg.org/web-animations-1/#animationplaybackevent> |
| `dom/event/mod.rs` | +1 −0 | **sin explicar** |
| `dom/event/mouseevent.rs` | +24 −0 | Cuánto se ha movido el ratón |
| `dom/event/wheelevent.rs` | +28 −0 | En las unidades antiguas una muesca de la rueda son 120, y al revés |
| `dom/eventsource.rs` | +1 −1 | **sin explicar** |
| `dom/globalscope/globalscope.rs` | +13 −2 | <https://wicg.github.io/scheduling-apis/#sec-patches-html-windoworworkerglobalscope> |
| `dom/html/document_metadata/htmllinkelement.rs` | +9 −0 | <https://html.spec.whatwg.org/multipage/#dom-link-sizes> |
| `dom/html/embedded_content/htmlcanvaselement.rs` | +8 −1 | Cambiar el tamaño borra el lienzo y hay que enseñarlo así |
| `dom/html/embedded_content/htmliframeelement.rs` | +66 −27 | Lo mismo para `src`, con la dirección ya calculada |
| `dom/html/embedded_content/htmlimageelement.rs` | +101 −4 | Con `loading=lazy`, lo que se descargará cuando la imagen se acerque a la pantalla |
| `dom/html/embedded_content/htmlmediaelement.rs` | +221 −75 | La fuente por fragmentos conectada, si la hay |
| `dom/html/embedded_content/htmlvideoelement.rs` | +12 −0 | La imagen es la misma que el vídeo, pero encogida |
| `dom/html/embedded_content/media_elements/media_frame_renderer.rs` | +2 −1 | El vídeo no es transparente; así se dibuja más rápido |
| `dom/html/form_controls/htmlinputelement.rs` | +2 −0 | El ancho natural del campo depende de `size` |
| `dom/html/form_controls/htmlselectelement.rs` | +176 −13 | Medidas de los demás navegadores |
| `dom/html/form_controls/htmltextareaelement.rs` | +1 −1 | **sin explicar** |
| `dom/html/form_controls/input_type/file_input_type.rs` | +4 −4 | **sin explicar** |
| `dom/html/form_controls/input_type/range_input_type.rs` | +5 −1 | El tirador no se sale de la barra en los extremos |
| `dom/html/htmlelement.rs` | +12 −1 | Los atributos que cambian la numeración de una lista |
| `dom/html/scripting/htmlscriptelement.rs` | +3 −0 | **sin explicar** |
| `dom/indexeddb/idbcursor.rs` | +54 −23 | Pide solo los registros que necesita el siguiente paso |
| `dom/indexeddb/idbindex.rs` | +157 −11 | Hasta `check_usable` |
| `dom/indexeddb/idbobjectstore.rs` | +100 −10 | Las claves de un valor en cada índice del almacén |
| `dom/indexeddb/idbrequest.rs` | +19 −1 | La ha hecho el motor; no hay a quién avisar con un evento |
| `dom/indexeddb/idbtransaction.rs` | +6 −0 | Ya no se puede deshacer, y acabar dos veces una transacción tumba la página |
| `dom/indexeddb/key.rs` | +91 −17 | También si es memoria compartida |
| `dom/intersectionobserver/intersectionobserver.rs` | +21 −1 | Dentro de un marco de otro sitio, el documento principal está en otro `ScriptThread` y no se puede medir |
| `dom/mathml/mathmlelement.rs` | +1 −1 | **sin explicar** |
| `dom/media/mediacapabilities.rs` (nuevo) | +80 −0 | <https://w3c.github.io/media-capabilities/> |
| `dom/media/mediasource.rs` (nuevo) | +384 −0 | <https://w3c.github.io/media-source/#mediasource> |
| `dom/media/mod.rs` | +4 −0 | **sin explicar** |
| `dom/media/sourcebuffer.rs` (nuevo) | +451 −0 | <https://w3c.github.io/media-source/#sourcebuffer> |
| `dom/media/sourcebufferlist.rs` (nuevo) | +88 −0 | <https://w3c.github.io/media-source/#sourcebufferlist> |
| `dom/mod.rs` | +2 −0 | **sin explicar** |
| `dom/navigator/navigator.rs` | +24 −0 | Guarda el mando justo en ese sitio de la lista |
| `dom/node/customelementregistry.rs` | +13 −13 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `dom/node/node.rs` | +66 −0 | Marca los elementos que dependen de un hijo añadido, o que se va a quitar, por un selector `:has()` |
| `dom/performance/performance.rs` | +11 −0 | Los tiempos de red no se guardan hasta acabar la carga, pero las páginas los usan desde sus primeros scripts |
| `dom/promise/promise.rs` | +36 −33 | **sin explicar** |
| `dom/raredata.rs` | +20 −0 | Las animaciones hechas con `animate()`, por orden, y lo que resulta de todas ellas en este momento |
| `dom/scheduling/mod.rs` (nuevo) | +12 −0 | Tareas con prioridad, <https://wicg.github.io/scheduling-apis/> |
| `dom/scheduling/scheduler.rs` (nuevo) | +466 −0 | **sin explicar** |
| `dom/scheduling/schedulingstate.rs` (nuevo) | +110 −0 | **sin explicar** |
| `dom/scheduling/taskcontroller.rs` (nuevo) | +54 −0 | **sin explicar** |
| `dom/scheduling/taskprioritychangeevent.rs` (nuevo) | +85 −0 | **sin explicar** |
| `dom/scheduling/tasksignal.rs` (nuevo) | +182 −0 | **sin explicar** |
| `dom/servoparser/mod.rs` | +4 −2 | Con la página cortada se enseña lo que ha llegado |
| `dom/shadowroot/shadowroot.rs` | +15 −0 | <https://w3c.github.io/pointerlock/#dom-documentorshadowroot-pointerlockelement> |
| `dom/stream/compressionstream.rs` | +2 −3 | Si la conversión falla, ya ha dejado puesta su excepción |
| `dom/stream/decompressionstream.rs` | +2 −3 | Si la conversión falla, ya ha dejado puesta su excepción |
| `dom/svg/mod.rs` | +1 −0 | **sin explicar** |
| `dom/svg/serializador.rs` (nuevo) | +551 −0 | (RustNav) |
| `dom/svg/svgelement.rs` | +77 −4 | Atributos de SVG que equivalen a una propiedad de CSS y que el motor no tenía en cuenta |
| `dom/svg/svgsvgelement.rs` | +143 −112 | Ya está anotado para volver a prepararse |
| `dom/timeranges.rs` | +7 −0 | `TimeRanges` solo puede dar números finitos a la página, y el reproductor contesta «infinito» o `NaN` en los directos |
| `dom/url/url.rs` | +25 −5 | Ver mediasource.rs |
| `dom/wakelock/wakelock.rs` | +65 −27 | Para soltarlos al ocultar la página y avisar a quien los tiene |
| `dom/wakelock/wakelocksentinel.rs` | +32 −3 | **sin explicar** |
| `dom/webgl/extensions/ext/exttexturefilteranisotropic.rs` | +2 −2 | La especificación también la ofrece en WebGL 2 |
| `dom/webgl/extensions/ext/mod.rs` | +2 −0 | **sin explicar** |
| `dom/webgl/extensions/ext/webglcompressedtextures3tc.rs` | +3 −2 | También existe en WebGL 2, y hay juegos que miran la lista |
| `dom/webgl/extensions/ext/webglcompressedtextures3tcsrgb.rs` (nuevo) | +86 −0 | ANGLE reparte estos formatos en extensiones con nombres distintos según la versión |
| `dom/webgl/extensions/ext/webgldebugshaders.rs` (nuevo) | +60 −0 | Extensión WEBGL_debug_shaders |
| `dom/webgl/extensions/extensions.rs` | +2 −0 | **sin explicar** |
| `dom/webgl/validations/tex_image_3d.rs` | +4 −4 | **sin explicar** |
| `dom/webgl/vertexarrayobject.rs` | +3 −1 | Solo lo exige ANGLE_instanced_arrays, no WebGL 2 |
| `dom/webgl/webgl2renderingcontext.rs` | +954 −273 | Se comparaba cada bloque con los búferes de todos los demás, y el tamaño del trozo enlazado se tomaba por su final |
| `dom/webgl/webglprogram.rs` | +19 −5 | El punto de enlace de cada bloque |
| `dom/webgl/webglrenderingcontext.rs` | +206 −170 | Sin opciones de lectura devuelve justo lo que ocupa la imagen, o todo lo que haya si no llega |
| `dom/webgl/webglshader.rs` | +11 −0 | Para `WEBGL_debug_shaders` |
| `dom/webgl/webgltexture.rs` | +5 −0 | FloorLog2(largest) + 1 |
| `dom/webgl/webglvertexarrayobject.rs` | +2 −2 | **sin explicar** |
| `dom/webgl/webglvertexarrayobjectoes.rs` | +2 −2 | **sin explicar** |
| `dom/window/idledeadline.rs` (nuevo) | +138 −0 | <https://w3c.github.io/requestidlecallback/> |
| `dom/window/mod.rs` | +2 −0 | **sin explicar** |
| `dom/window/scroll_snap.rs` (nuevo) | +789 −0 | <https://drafts.csswg.org/css-scroll-snap-1/> |
| `dom/window/scrolling_box.rs` | +53 −19 | Un elemento que solo se ve en parte se acaba de mostrar por el lado más cercano |
| `dom/window/window.rs` | +264 −15 | Direcciones `blob:` que llevan a un `MediaSource` |
| `dom/window/windowproxy.rs` | +8 −5 | La ventana vive en otro hilo y solo se conocen los nombres de los marcos que están en este, que son justo los del mismo origen que quien pregunta |
| `dom/workers/dedicatedworkerglobalscope.rs` | +36 −5 | Limpia al terminar el worker, también si ha fallado, igual que hace `SharedWorker` |
| `dom/workers/workerglobalscope.rs` | +7 −4 | **sin explicar** |
| `dom/worklet/paintworkletglobalscope.rs` | +5 −0 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `dom/xmlhttprequest/xmlhttprequest.rs` | +3 −1 | La respuesta pasa a ser un error de red, sin cuerpo |
| `event_loop/script_thread.rs` | +64 −3 | Última vez que una página cambió algo en pantalla |
| `event_loop/svg_font.rs` | +33 −42 | Cada dibujo tiene su propia base de fuentes, así que no se puede recordar el identificador de una para la siguiente: el texto desaparecía a partir del segundo dibujo |
| `event_loop/timers.rs` | +110 −15 | El número que ve la página con `requestIdleCallback` |
| `fetch/fetch.rs` | +1 −1 | **sin explicar** |
| `layout_dom/servo_dangerous_style_element.rs` | +69 −10 | Apunta el tamaño de un contenedor y devuelve el que tenía |
| `layout_dom/servo_layout_node.rs` | +5 −0 | La dirección con la que se vuelve a crear este nodo con `new` |
| `navigation.rs` | +3 −0 | Un archivo que abre el usuario, y no una página |
| `runtime/job_queue.rs` | +102 −14 | <https://wicg.github.io/scheduling-apis/#sec-patches-html-hostmakejobcallback> |
| `runtime/script_runtime.rs` | +139 −132 | **sin explicar** |
| `scripting/module_loading.rs` | +68 −59 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `scripting/script_execution.rs` | +5 −2 | Un fallo del motor dentro de esta llamada tiene que seguir su camino |
| `scripting/script_module.rs` | +135 −128 | **sin explicar** |
| `tasks/task_manager.rs` | +1 −0 | **sin explicar** |
| `tasks/task_source.rs` | +3 −0 | <https://wicg.github.io/scheduling-apis/#posted-task-task-source> |

## servo-script-bindings

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `buffer_source.rs` | +318 −6 | Si `object` es un `SharedArrayBuffer` o una vista de uno |
| `build.rs` | +5 −0 | El de `.cargo/config.toml`, si está puesto |
| `codegen/Bindings.conf` | +72 −9 | Tareas con prioridad |
| `codegen/codegen.py` | +36 −13 | Sin [AllowShared], la memoria compartida es siempre un TypeError, también en las uniones (https://webidl.spec.whatwg.org/#es-buffer-source-types) |
| `interface.rs` | +4 −1 | Hay juegos que usan operaciones atómicas aunque tengan un solo hilo |
| `webidls/Animatable.webidl` | +3 −2 | **sin explicar** |
| `webidls/Animation.webidl` | +30 −23 | Estaba casi todo sin hacer |
| `webidls/AnimationPlaybackEvent.webidl` (nuevo) | +18 −0 | Https://drafts.csswg.org/web-animations-1/#animationplaybackevent |
| `webidls/BaseAudioContext.webidl` | +2 −2 | **sin explicar** |
| `webidls/BufferSource.webidl` | +4 −0 | Aquí [AllowShared] ArrayBuffer acepta también un SharedArrayBuffer |
| `webidls/CSSAnimation.webidl` (nuevo) | +10 −0 | Https://drafts.csswg.org/css-animations-2/#the-CSSAnimation-interface |
| `webidls/CSSContainerRule.webidl` (nuevo) | +12 −0 | Https://drafts.csswg.org/css-conditional-5/#the-csscontainerrule-interface |
| `webidls/CSSCounterStyleRule.webidl` (nuevo) | +10 −0 | **sin explicar** |
| `webidls/CSSTransition.webidl` (nuevo) | +10 −0 | Https://drafts.csswg.org/css-transitions-2/#the-CSSTransition-interface |
| `webidls/CanvasRenderingContext2D.webidl` | +18 −4 | **sin explicar** |
| `webidls/Clipboard.webidl` | +1 −1 | **sin explicar** |
| `webidls/Document.webidl` | +8 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-document-interface |
| `webidls/DocumentOrShadowRoot.webidl` | +11 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-documentorshadowroot-mixin |
| `webidls/DynamicsCompressorNode.webidl` (nuevo) | +29 −0 | Sin más detalle |
| `webidls/Element.webidl` | +9 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-element-interface |
| `webidls/HTMLImageElement.webidl` | +2 −0 | **sin explicar** |
| `webidls/HTMLLinkElement.webidl` | +2 −1 | also has obsolete members |
| `webidls/HTMLMediaElement.webidl` | +1 −1 | **sin explicar** |
| `webidls/IDBIndex.webidl` | +8 −7 | Hasta `count` |
| `webidls/IdleDeadline.webidl` (nuevo) | +22 −0 | Https://w3c.github.io/requestidlecallback/ |
| `webidls/KeyframeEffect.webidl` | +5 −5 | **sin explicar** |
| `webidls/MediaCapabilities.webidl` (nuevo) | +43 −0 | Https://w3c.github.io/media-capabilities/ |
| `webidls/MediaSource.webidl` (nuevo) | +33 −0 | Https://w3c.github.io/media-source/#mediasource |
| `webidls/MouseEvent.webidl` | +5 −0 | Https://w3c.github.io/pointerlock/#extensions-to-the-mouseevent-interface |
| `webidls/Scheduler.webidl` (nuevo) | +36 −0 | Https://wicg.github.io/scheduling-apis/ |
| `webidls/SourceBuffer.webidl` (nuevo) | +29 −0 | Https://w3c.github.io/media-source/#sourcebuffer |
| `webidls/SourceBufferList.webidl` (nuevo) | +15 −0 | Https://w3c.github.io/media-source/#sourcebufferlist |
| `webidls/TaskController.webidl` (nuevo) | +16 −0 | Https://wicg.github.io/scheduling-apis/#sec-task-controller |
| `webidls/TaskPriorityChangeEvent.webidl` (nuevo) | +16 −0 | Https://wicg.github.io/scheduling-apis/#sec-task-priority-change-event |
| `webidls/TaskSignal.webidl` (nuevo) | +18 −0 | Https://wicg.github.io/scheduling-apis/#sec-task-signal |
| `webidls/TextDecoder.webidl` | +1 −1 | **sin explicar** |
| `webidls/URL.webidl` | +1 −1 | **sin explicar** |
| `webidls/WEBGLCompressedTextureS3TCsRGB.webidl` (nuevo) | +20 −0 | Sin más detalle |
| `webidls/WEBGLDebugShaders.webidl` (nuevo) | +16 −0 | Sin más detalle |
| `webidls/WakeLock.webidl` | +2 −2 | **sin explicar** |
| `webidls/WaveShaperNode.webidl` (nuevo) | +28 −0 | Sin más detalle |
| `webidls/WebGL2RenderingContext.webidl` | +56 −53 | Lo que sigue sobre texturas 3D |
| `webidls/WebGLRenderingContext.webidl` | +9 −9 | **sin explicar** |
| `webidls/WheelEvent.webidl` | +4 −0 | No es estándar, pero lo tienen todos y muchos juegos lo usan |

## servo-storage

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `indexeddb/engines/sqlite.rs` | +149 −22 | El registro y sus índices se guardan juntos o no se guardan |
| `indexeddb/engines/sqlite/indices.rs` (nuevo) | +324 −0 | Los datos de los índices |
| `indexeddb/mod.rs` | +17 −0 | Si la cancelada era la que estaba en curso, le toca a la siguiente; antes se quedaba esperando para siempre |

## servo-storage-traits

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `indexeddb.rs` | +59 −0 | Los registros que ya había repiten una clave de un índice único |

## servo-wakelock

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `lib.rs` | +31 −7 | En Windows la pantalla se queda encendida de verdad |

## servo-webgl

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `webgl_thread.rs` | +160 −0 | Hasta `CopyTexSubImage3D` |

## stylo

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `device/servo.rs` | +3 −3 | **sin explicar** |
| `dom.rs` | +6 −0 | Si la página anima esa propiedad con `animate()`, o ha dejado de hacerlo en este cambio de estilo |
| `matching.rs` | +3 −11 | Las animaciones terminadas se conservan mientras el estilo las nombre |
| `properties/longhands.toml` | +40 −59 | También en Servo, para `display: -webkit-box` |
| `properties/shorthands.rs` | +1 −1 | También en Servo |
| `properties/shorthands.toml` | +1 −9 | **sin explicar** |
| `servo/animation.rs` | +330 −32 | El tiempo que la página le ha puesto a una animación CSS con la API Web Animations (`pause()`, `currentTime`…), en segundos |
| `servo/media_features.rs` | +207 −1 | Características de la pantalla que no cambian en un navegador de escritorio |
| `servo/restyle_damage.rs` | +10 −0 | Si alguna capa de `mask-image` tiene imagen |
| `servo/selector_parser.rs` | +7 −3 | Los nombres que usan las páginas para rediseñar controles |
| `style_adjuster.rs` | +248 −0 | `-webkit-box` es la versión antigua de flexbox |
| `stylesheets/rule_parser.rs` | +2 −2 | También en Servo |
| `values/specified/box.rs` | +32 −4 | Los estados de casillas y botones redondos, que solo usa la hoja de estilos del navegador para decir cómo dibujarlos |
| `values/specified/length.rs` | +10 −8 | Con las medidas de Arial, que es la letra de los campos de texto y la que da el ancho que tienen en los demás navegadores |

## stylo_atoms

| Archivo | Líneas | Primer motivo |
|---|---|---|
| `static_atoms.txt` | +13 −0 | **sin explicar** |
