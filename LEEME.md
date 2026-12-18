# RustNav

Navegador web ligero para Windows, escrito en Rust. Usa el motor [Servo](https://servo.org), no Chromium.

## Usarlo

Abre `RustNav\RustNav.exe`. Los dos archivos `.dll` de esa carpeta tienen que estar junto al programa.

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

En `vendor\` hay seis librerías con cambios pequeños. En el código están señalados como «Cambio local de Oxido», el nombre anterior del navegador:

- `mozangle`: presenta la imagen con el modo «flip» de DirectX. Sin él, la ventana sale en blanco en algunos equipos.
- `servo-script`: corrige las listas desplegables, que se cerraban al primer clic; añade `document.all` (sin él YouTube dejaba en blanco los resultados de búsqueda) y prepara los iconos SVG con los colores de la página (`dom/svg/serializador.rs`).
- `servo-constellation`: al pedir otra dirección, cancela la que aún está cargando. El original ignoraba la nueva.
- `servo-layout`: da estilo a lo que hay dentro de un `<svg>` y vuelve a dibujarlo si cambia de color.
- `servo-net`: dibuja al momento los iconos SVG pequeños (antes parpadeaban) y respeta sus proporciones.
- `servo-default-resources`: páginas de error en español.

Al actualizar Servo hay que volver a aplicarlos o quitarlos de `[patch.crates-io]` en `Cargo.toml`.

## Limitaciones

- No reproduce vídeo ni audio (haría falta añadir GStreamer) ni contenido con DRM.
- No tiene extensiones, impresión, gestor de contraseñas ni geolocalización.
- Algunas webs complejas se ven o funcionan peor que en Chrome o Firefox. Por ejemplo, los iconos hechos con `mask-image` salen como cuadrados.
- En Windows, Servo no aísla las páginas en una caja de arena. Para banca y cuentas delicadas usa un navegador que lo haga.
