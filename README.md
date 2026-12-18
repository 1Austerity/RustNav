# RustNav

Navegador web ligero para Windows, escrito en Rust. Usa el motor [Servo](https://servo.org), no Chromium.

## Qué tiene

- Pestañas arriba o en el lateral, fijadas y con buscador. Las cerradas se pueden reabrir.
- Marcadores, historial, descargas, búsqueda en la página y ventanas privadas.
- Bloqueo de rastreadores y publicidad.
- Vídeo y sonido sin instalar nada: YouTube, Shorts, TikTok, Twitch, Dailymotion y Vimeo.
- Temas claro y oscuro, con colores y fondos a elegir.
- Si una página se cae, se recarga sola y las demás pestañas siguen funcionando.

## Novedades de esta versión

- Se reproducen vídeos, también los que llegan por fragmentos y los directos.
- Desaparecen el parpadeo y los cuadros negros de los dibujos SVG.
- Muchas más webs se ven como en un navegador normal: formularios, columnas, listas, máscaras, animaciones, tablas y textos cortados.
- Canva y WhatsApp Web ya no rechazan el navegador.

## Usarlo

El repositorio no incluye el programa compilado: primero hay que [compilarlo](#compilarlo). Después abre `RustNav\RustNav.exe`. Los dos archivos `.dll` de esa carpeta tienen que estar junto al programa.

| Atajo | Acción |
|---|---|
| Ctrl+T / Ctrl+W | Abrir / cerrar pestaña |
| Ctrl+Mayús+T | Reabrir la última pestaña cerrada |
| Ctrl+Mayús+A | Buscar entre las pestañas |
| Ctrl+L | Ir a la barra de direcciones |
| Ctrl+Mayús+N | Ventana privada |
| Ctrl+D | Guardar en marcadores |
| Ctrl+F | Buscar en la página |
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

## Cambios en librerías ajenas

En `vendor\` hay doce librerías con cambios. En el código están señalados como «Cambio local de Oxido», el nombre anterior del navegador:

- `mozangle`: presenta la imagen con el modo «flip» de DirectX. Sin él, la ventana sale en blanco en algunos equipos.
- `servo-script` y `servo-script-bindings`: añaden lo que usan las webs y faltaba: vídeo por fragmentos (`MediaSource`), animaciones desde JavaScript, `requestIdleCallback`, `document.all`, desplazamiento suave, cuadros de diálogo, marcos con nombre entre webs distintas y tiempos de carga. Corrigen listas desplegables, campos de formulario y WebGL, y preparan los SVG con los estilos de la página (`dom/svg/serializador.rs`).
- `servo-constellation`: al pedir otra dirección, cancela la que aún está cargando. Si una página se cae, se recarga sola y no arrastra a las demás.
- `servo-layout` y `servo-layout-api`: estilo dentro de `<svg>`, máscaras y recortes, columnas, listas y contadores, puntos suspensivos, `contain`, `:has()`, medidas de flex, tablas y campos de texto. Un fallo al maquetar ya no deja la página en blanco.
- `stylo` y `stylo_atoms`: reglas `@container`, `@counter-style` y otras propiedades de CSS.
- `servo-fonts`: parte las palabras largas y reconoce los nombres y las medidas de las fuentes de Windows.
- `servo-net`: dibuja los SVG sin parpadeo, también los animados, y respeta sus proporciones.
- `servo-storage`: cancelar una base de datos a medio crear ya no la bloquea.
- `servo-default-resources`: páginas de error en español.

Al actualizar Servo hay que volver a aplicarlos o quitarlos de `[patch.crates-io]` en `Cargo.toml`.

Además, `src\compat.js` completa en cada página algunas funciones de JavaScript que el motor no trae, y `medios\` reproduce vídeo y sonido con los descodificadores de Windows (no hace falta instalar nada).

El navegador se identifica ante las webs como Firefox. Con el nombre propio o el de Servo, algunas niegan la entrada (Canva y WhatsApp, por ejemplo).

## Limitaciones

- No reproduce contenido con protección DRM: Netflix, Spotify y algunos vídeos de Vimeo.
- No tiene extensiones, impresión, gestor de contraseñas ni geolocalización.
- Algunas webs complejas se ven o funcionan peor que en Chrome o Firefox, o gastan más procesador. Del motor faltan, entre otras cosas, `subgrid`, el texto vertical, `scroll-snap`, la división de palabras con guion, el estilo de las barras de desplazamiento y WebGL en segundo plano.
- Algunas webs piden demostrar que no eres un robot más a menudo que con un navegador conocido.
- En Windows, Servo no aísla las páginas en una caja de arena. Para banca y cuentas delicadas usa un navegador que lo haga.
