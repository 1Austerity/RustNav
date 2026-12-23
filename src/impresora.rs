//! Las impresoras de Windows: el cuadro para elegir una y el envío de las hojas.
//!
//! Todo ocurre en un hilo por trabajo, porque el cuadro de Windows no vuelve hasta que el
//! usuario elige y algunas impresoras tardan segundos en aceptar una hoja.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use image::RgbaImage;
use windows::Win32::Foundation::{COLORREF, GlobalFree, HWND, SIZE};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET,
    DEFAULT_PITCH, DEFAULT_QUALITY, DIB_RGB_COLORS, DeleteDC, DeleteObject, FW_NORMAL,
    GetDeviceCaps, GetTextExtentPoint32W, HALFTONE, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY,
    OUT_DEFAULT_PRECIS, PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY,
    SelectObject, SetBkMode, SetBrushOrgEx, SetStretchBltMode, SetTextColor, StretchDIBits,
    TRANSPARENT, TextOutW, VERTRES,
};
use windows::Win32::Storage::Xps::{
    AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Controls::Dialogs::{
    PD_NOCURRENTPAGE, PD_NOSELECTION, PD_PAGENUMS, PD_RESULT_PRINT, PD_RETURNDC,
    PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW, PRINTPAGERANGE, PrintDlgExW, START_PAGE_GENERAL,
};
use windows::core::{HSTRING, PCWSTR, w};

/// Lo que rodea a la página en cada hoja. Los demás navegadores usan también 1 cm.
const MARGEN_CM: f32 = 1.0;
/// Más detalle no se distingue en una pantalla impresa y multiplica la memoria.
const PPP_MAXIMOS: f32 = 300.0;
/// Las imágenes más altas se mandan en franjas, que hay controladores que no las admiten enteras.
const FRANJA: usize = 512;

/// Las medidas de una hoja, en puntos de la impresora.
#[derive(Clone, Copy, Debug)]
struct Papel {
    /// Zona donde puede imprimir y dónde empieza dentro del papel.
    imprimible: (i32, i32),
    borde: (i32, i32),
    total: (i32, i32),
    ppp: (i32, i32),
}

/// El hueco de una hoja para la página.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hoja {
    /// En píxeles CSS, 96 por pulgada.
    pub css: (f32, f32),
    /// Lo que mide la imagen que se imprime en él.
    pub pixeles: (u32, u32),
}

/// Lo que se escribe en los márgenes.
#[derive(Clone, Default)]
pub struct Rotulos {
    pub titulo: String,
    pub direccion: String,
    pub fecha: String,
}

pub enum Suceso {
    /// El usuario ha cerrado el cuadro sin imprimir.
    Descartado,
    /// Ya hay impresora; dice qué hojas quiere, contando desde 1, o ninguna si son todas.
    Elegida(Hoja, Vec<(usize, usize)>),
    HojaHecha,
    Terminado,
    Fallo(String),
}

pub struct ImagenDeHoja {
    pub imagen: RgbaImage,
    pub numero: usize,
    pub total: usize,
}

enum Orden {
    Hoja(ImagenDeHoja),
    Terminar,
}

/// Un trabajo de impresión. Si se suelta sin terminarlo, se cancela.
pub struct Trabajo {
    ordenes: Sender<Orden>,
    sucesos: Receiver<Suceso>,
}

impl Trabajo {
    /// Abre el cuadro de Windows encima de `ventana`.
    pub fn nuevo(
        ventana: isize,
        nombre: String,
        rotulos: Option<Rotulos>,
        avisar: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (ordenes, recibidas) = channel();
        let (enviados, sucesos) = channel();
        EN_MARCHA.fetch_add(1, Ordering::SeqCst);
        thread::spawn(move || {
            let contar = |suceso| {
                let _ = enviados.send(suceso);
                avisar();
            };
            if let Err(error) = trabajar(ventana, &nombre, rotulos.as_ref(), &recibidas, &contar) {
                contar(Suceso::Fallo(error));
            }
            EN_MARCHA.fetch_sub(1, Ordering::SeqCst);
        });
        Self { ordenes, sucesos }
    }

    pub fn suceso(&self) -> Option<Suceso> {
        self.sucesos.try_recv().ok()
    }

    pub fn imprimir(&self, hoja: ImagenDeHoja) {
        let _ = self.ordenes.send(Orden::Hoja(hoja));
    }

    pub fn terminar(&self) {
        let _ = self.ordenes.send(Orden::Terminar);
    }
}

/// Trabajos sin terminar.
static EN_MARCHA: AtomicUsize = AtomicUsize::new(0);

/// Da tiempo a que la impresora reciba lo que ya se le ha mandado.
pub fn esperar() {
    let limite = Instant::now() + Duration::from_secs(20);
    while EN_MARCHA.load(Ordering::SeqCst) > 0 && Instant::now() < limite {
        thread::sleep(Duration::from_millis(50));
    }
}

/// El dispositivo donde se dibujan las hojas.
struct Impresora {
    hdc: HDC,
    /// El archivo de salida, si no lo pregunta el controlador.
    salida: Option<HSTRING>,
}

impl Drop for Impresora {
    fn drop(&mut self) {
        // SAFETY: el contexto es nuestro y no se usa después.
        unsafe {
            let _ = DeleteDC(self.hdc);
        }
    }
}

fn trabajar(
    ventana: isize,
    nombre: &str,
    rotulos: Option<&Rotulos>,
    ordenes: &Receiver<Orden>,
    contar: &dyn Fn(Suceso),
) -> Result<(), String> {
    #[cfg(feature = "pruebas")]
    if let Some(destino) = std::env::var_os("RUSTNAV_IMPRIME") {
        let destino = std::path::PathBuf::from(destino);
        if destino.extension().is_none_or(|e| e != "pdf") {
            return en_imagenes(&destino, ordenes, contar);
        }
        let impresora = pruebas::a_pdf(&destino)?;
        return imprimir(&impresora, Vec::new(), nombre, rotulos, ordenes, contar);
    }

    match elegir(ventana)? {
        Some((impresora, rangos)) => {
            imprimir(&impresora, rangos, nombre, rotulos, ordenes, contar)
        },
        None => {
            contar(Suceso::Descartado);
            Ok(())
        },
    }
}

/// El cuadro de Windows. Devuelve la impresora y las hojas elegidas.
fn elegir(ventana: isize) -> Result<Option<(Impresora, Vec<(usize, usize)>)>, String> {
    let mut rangos = [PRINTPAGERANGE::default(); 16];
    // SAFETY: las estructuras viven hasta que vuelve el cuadro, y lo que reserva se libera aquí.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut cuadro = PRINTDLGEXW {
            lStructSize: size_of::<PRINTDLGEXW>() as u32,
            hwndOwner: HWND(ventana as *mut _),
            Flags: PD_RETURNDC
                | PD_USEDEVMODECOPIESANDCOLLATE
                | PD_NOSELECTION
                | PD_NOCURRENTPAGE,
            nMaxPageRanges: rangos.len() as u32,
            lpPageRanges: rangos.as_mut_ptr(),
            nMinPage: 1,
            nMaxPage: 9999,
            nCopies: 1,
            nStartPage: START_PAGE_GENERAL,
            ..Default::default()
        };
        let resultado = PrintDlgExW(&mut cuadro);
        for memoria in [cuadro.hDevMode, cuadro.hDevNames] {
            if !memoria.is_invalid() {
                let _ = GlobalFree(Some(memoria));
            }
        }
        if com.is_ok() {
            CoUninitialize();
        }
        let impresora = (!cuadro.hDC.is_invalid()).then(|| Impresora {
            hdc: cuadro.hDC,
            salida: None,
        });
        resultado.map_err(|e| format!("Windows no ha podido abrir el cuadro de impresión: {e}"))?;
        if cuadro.dwResultAction != PD_RESULT_PRINT {
            return Ok(None);
        }
        let Some(impresora) = impresora else {
            return Err("La impresora no responde".to_owned());
        };
        let elegidas = if cuadro.Flags.contains(PD_PAGENUMS) {
            rangos[..(cuadro.nPageRanges as usize).min(rangos.len())]
                .iter()
                .map(|r| (r.nFromPage as usize, r.nToPage as usize))
                .collect()
        } else {
            Vec::new()
        };
        Ok(Some((impresora, elegidas)))
    }
}

impl Papel {
    fn de(hdc: HDC) -> Self {
        // SAFETY: solo lee las medidas de un contexto válido.
        let medida = |indice| unsafe { GetDeviceCaps(Some(hdc), indice) };
        Self {
            imprimible: (medida(HORZRES), medida(VERTRES)),
            borde: (medida(PHYSICALOFFSETX), medida(PHYSICALOFFSETY)),
            total: (medida(PHYSICALWIDTH), medida(PHYSICALHEIGHT)),
            ppp: (medida(LOGPIXELSX).max(1), medida(LOGPIXELSY).max(1)),
        }
    }

    /// Dónde va la página dentro de la zona imprimible: esquina y tamaño.
    fn hueco(&self) -> (i32, i32, i32, i32) {
        let eje = |imprimible: i32, borde: i32, total: i32, ppp: i32| {
            let margen = (MARGEN_CM / 2.54 * ppp as f32).round() as i32;
            let desde = (margen - borde).max(0);
            let hasta = (total - margen - borde).min(imprimible);
            // Un papel sin medidas o más pequeño que sus márgenes: se usa entero.
            if hasta - desde < ppp / 2 {
                (0, imprimible.max(1))
            } else {
                (desde, hasta - desde)
            }
        };
        let (x, ancho) = eje(self.imprimible.0, self.borde.0, self.total.0, self.ppp.0);
        let (y, alto) = eje(self.imprimible.1, self.borde.1, self.total.1, self.ppp.1);
        (x, y, ancho, alto)
    }

    fn hoja(&self) -> Hoja {
        let (_, _, ancho, alto) = self.hueco();
        let pulgadas = (
            ancho as f32 / self.ppp.0 as f32,
            alto as f32 / self.ppp.1 as f32,
        );
        let ppp = (self.ppp.0 as f32).min(PPP_MAXIMOS);
        // Un cartel no cabe en una imagen de la tarjeta gráfica.
        let ppp = ppp.min(8000.0 / pulgadas.0.max(pulgadas.1));
        Hoja {
            css: (pulgadas.0 * 96.0, pulgadas.1 * 96.0),
            pixeles: (
                (pulgadas.0 * ppp).round().max(1.0) as u32,
                (pulgadas.1 * ppp).round().max(1.0) as u32,
            ),
        }
    }
}

fn imprimir(
    impresora: &Impresora,
    rangos: Vec<(usize, usize)>,
    nombre: &str,
    rotulos: Option<&Rotulos>,
    ordenes: &Receiver<Orden>,
    contar: &dyn Fn(Suceso),
) -> Result<(), String> {
    let papel = Papel::de(impresora.hdc);
    contar(Suceso::Elegida(papel.hoja(), rangos));

    let mut empezado = false;
    let resultado = loop {
        match ordenes.recv() {
            Ok(Orden::Hoja(hoja)) => {
                if !empezado {
                    if let Err(error) = empezar(impresora, nombre) {
                        return Err(error);
                    }
                    empezado = true;
                }
                if let Err(error) = dibujar(impresora.hdc, &papel, &hoja, rotulos) {
                    break Err(error);
                }
                contar(Suceso::HojaHecha);
            },
            Ok(Orden::Terminar) => break Ok(true),
            // La ventana lo ha cancelado.
            Err(_) => break Ok(false),
        }
    };
    if !empezado {
        return resultado.map(|_| ());
    }
    // SAFETY: el documento está empezado en este contexto.
    unsafe {
        match resultado {
            Ok(true) if EndDoc(impresora.hdc) > 0 => {
                contar(Suceso::Terminado);
                Ok(())
            },
            Ok(true) => Err(ultimo_error("La impresora no ha terminado el trabajo")),
            Ok(false) => {
                AbortDoc(impresora.hdc);
                Ok(())
            },
            Err(error) => {
                AbortDoc(impresora.hdc);
                Err(error)
            },
        }
    }
}

fn empezar(impresora: &Impresora, nombre: &str) -> Result<(), String> {
    let nombre = HSTRING::from(nombre);
    let documento = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: PCWSTR(nombre.as_ptr()),
        lpszOutput: impresora
            .salida
            .as_ref()
            .map_or(PCWSTR::null(), |ruta| PCWSTR(ruta.as_ptr())),
        ..Default::default()
    };
    // SAFETY: los textos viven durante la llamada.
    if unsafe { StartDocW(impresora.hdc, &documento) } <= 0 {
        // También pasa si el usuario cierra el cuadro donde se elige el archivo PDF.
        return Err(ultimo_error("La impresora no ha aceptado el trabajo"));
    }
    Ok(())
}

fn ultimo_error(que: &str) -> String {
    format!("{que}: {}", windows::core::Error::from_thread().message())
}

fn dibujar(
    hdc: HDC,
    papel: &Papel,
    hoja: &ImagenDeHoja,
    rotulos: Option<&Rotulos>,
) -> Result<(), String> {
    // SAFETY: el contexto es válido y cada franja mide lo que dice su cabecera.
    unsafe {
        if StartPage(hdc) <= 0 {
            return Err(ultimo_error("La impresora no ha aceptado la hoja"));
        }
        SetStretchBltMode(hdc, HALFTONE);
        let _ = SetBrushOrgEx(hdc, 0, 0, None);

        let (x, y, ancho, _) = papel.hueco();
        let (columnas, filas) = (
            hoja.imagen.width() as usize,
            hoja.imagen.height() as usize,
        );
        // La escala vertical sale de la horizontal, aunque la impresora no tenga la misma
        // resolución en las dos direcciones.
        let escala = ancho as f32 / columnas.max(1) as f32 * papel.ppp.1 as f32
            / papel.ppp.0 as f32;
        // Cada fila del mapa de bits ocupa un múltiplo de cuatro bytes.
        let largo = (columnas * 3).next_multiple_of(4);
        let mut franja = Vec::with_capacity(largo * FRANJA);
        for (i, pixeles) in hoja
            .imagen
            .as_raw()
            .chunks(columnas.max(1) * 4 * FRANJA)
            .enumerate()
        {
            franja.clear();
            let altura = pixeles.len() / (columnas * 4);
            for fila in pixeles.chunks_exact(columnas * 4) {
                let inicio = franja.len();
                for p in fila.chunks_exact(4) {
                    franja.extend_from_slice(&[p[2], p[1], p[0]]);
                }
                franja.resize(inicio + largo, 0);
            }
            let cabecera = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: columnas as i32,
                    // Negativa: la primera fila es la de arriba.
                    biHeight: -(altura as i32),
                    biPlanes: 1,
                    biBitCount: 24,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let en_papel = |fila: usize| y + (fila.min(filas) as f32 * escala).round() as i32;
            let (arriba, abajo) = (en_papel(i * FRANJA), en_papel(i * FRANJA + altura));
            if StretchDIBits(
                hdc,
                x,
                arriba,
                ancho,
                abajo - arriba,
                0,
                0,
                columnas as i32,
                altura as i32,
                Some(franja.as_ptr().cast()),
                &cabecera,
                DIB_RGB_COLORS,
                SRCCOPY,
            ) == 0
            {
                return Err(ultimo_error("La impresora no ha aceptado la imagen"));
            }
        }

        if let Some(rotulos) = rotulos {
            rotular(hdc, papel, rotulos, hoja.numero, hoja.total);
        }
        if EndPage(hdc) <= 0 {
            return Err(ultimo_error("La impresora no ha terminado la hoja"));
        }
    }
    Ok(())
}

/// Título y fecha arriba, dirección y número de hoja abajo, en letra pequeña.
///
/// # Safety
/// `hdc` tiene que ser un contexto válido con una hoja empezada.
unsafe fn rotular(hdc: HDC, papel: &Papel, rotulos: &Rotulos, numero: usize, total: usize) {
    let (x, y, ancho, alto) = papel.hueco();
    unsafe {
        let letra = CreateFontW(
            -(papel.ppp.1 * 7 / 72),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            DEFAULT_PITCH.0.into(),
            w!("Segoe UI"),
        );
        let anterior = SelectObject(hdc, letra.into());
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(0x0050_5050));

        let medir = |texto: &[u16]| {
            let mut tamano = SIZE::default();
            let _ = GetTextExtentPoint32W(hdc, texto, &mut tamano);
            tamano
        };
        let escribir = |izquierda: &str, derecha: &str, abajo: bool| {
            let derecha: Vec<u16> = derecha.encode_utf16().collect();
            let hueco = medir(&derecha);
            // El de la izquierda se recorta si no cabe junto al otro.
            let libre = ancho - hueco.cx - hueco.cy;
            let mut corto: Vec<u16> = izquierda.encode_utf16().collect();
            let mut recortado = false;
            while medir(&corto).cx > libre && !corto.is_empty() {
                corto.truncate(corto.len() * 9 / 10);
                recortado = true;
            }
            if recortado {
                // Sin la mitad de un carácter de dos piezas.
                if corto.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
                    corto.pop();
                }
                corto.push(u16::from(b'.'));
                corto.push(u16::from(b'.'));
            }
            // En mitad del margen; si no cabe ahí, no se escribe.
            let fila = if abajo {
                y + alto + (papel.total.1 - papel.borde.1 - y - alto - hueco.cy) / 2
            } else {
                (y - papel.borde.1 - hueco.cy) / 2
            };
            if fila < 0 || fila + hueco.cy > papel.imprimible.1 {
                return;
            }
            let _ = TextOutW(hdc, x, fila, &corto);
            let _ = TextOutW(hdc, x + ancho - hueco.cx, fila, &derecha);
        };
        escribir(&rotulos.titulo, &rotulos.fecha, false);
        escribir(&rotulos.direccion, &format!("{numero}/{total}"), true);

        SelectObject(hdc, anterior);
        let _ = DeleteObject(letra.into());
    }
}

#[cfg(feature = "pruebas")]
mod pruebas {
    use std::path::Path;

    use windows::Win32::Graphics::Gdi::CreateDCW;

    use super::*;

    /// La impresora «Microsoft Print to PDF», sin que pregunte dónde guardar el archivo.
    pub fn a_pdf(ruta: &Path) -> Result<Impresora, String> {
        // SAFETY: los textos son constantes.
        let hdc = unsafe {
            CreateDCW(
                w!("WINSPOOL"),
                w!("Microsoft Print to PDF"),
                PCWSTR::null(),
                None,
            )
        };
        if hdc.is_invalid() {
            return Err(ultimo_error("No está la impresora de PDF"));
        }
        Ok(Impresora {
            hdc,
            salida: Some(HSTRING::from(ruta.as_os_str())),
        })
    }
}

/// Para las pruebas: un A4 a 144 puntos por pulgada que se guarda en imágenes.
#[cfg(feature = "pruebas")]
fn en_imagenes(
    carpeta: &std::path::Path,
    ordenes: &Receiver<Orden>,
    contar: &dyn Fn(Suceso),
) -> Result<(), String> {
    let papel = Papel {
        imprimible: (1191, 1684),
        borde: (0, 0),
        total: (1191, 1684),
        ppp: (144, 144),
    };
    contar(Suceso::Elegida(papel.hoja(), Vec::new()));
    loop {
        match ordenes.recv() {
            Ok(Orden::Hoja(hoja)) => {
                let ruta = carpeta.join(format!("hoja-{}-de-{}.png", hoja.numero, hoja.total));
                hoja.imagen.save(&ruta).map_err(|e| e.to_string())?;
                contar(Suceso::HojaHecha);
            },
            Ok(Orden::Terminar) => {
                contar(Suceso::Terminado);
                return Ok(());
            },
            Err(_) => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn papel(ppp: i32, borde: i32) -> Papel {
        // Un A4.
        let total = (
            (21.0 / 2.54 * ppp as f32).round() as i32,
            (29.7 / 2.54 * ppp as f32).round() as i32,
        );
        Papel {
            imprimible: (total.0 - 2 * borde, total.1 - 2 * borde),
            borde: (borde, borde),
            total,
            ppp: (ppp, ppp),
        }
    }

    #[test]
    fn el_hueco_no_depende_del_borde_de_la_impresora() {
        let sin_borde = papel(600, 0).hueco();
        let con_borde = papel(600, 100).hueco();
        assert_eq!(sin_borde.0, con_borde.0 + 100);
        assert_eq!((sin_borde.2, sin_borde.3), (con_borde.2, con_borde.3));
        // Un borde mayor que el margen lo reduce.
        assert_eq!(papel(600, 400).hueco().0, 0);
    }

    #[test]
    fn la_hoja_mide_lo_mismo_en_css_con_cualquier_impresora() {
        let hoja = papel(600, 0).hoja();
        assert!((hoja.css.0 - 718.0).abs() < 1.0, "{hoja:?}");
        assert!((hoja.css.1 - 1047.0).abs() < 1.0, "{hoja:?}");
        assert_eq!(hoja.pixeles.0, (hoja.css.0 / 96.0 * PPP_MAXIMOS).round() as u32);
        let basta = papel(96, 0).hoja();
        assert_eq!(basta.pixeles.0, basta.css.0.round() as u32);
        assert!((hoja.css.0 - basta.css.0).abs() < 1.0);
    }

    #[test]
    fn un_papel_sin_medidas_se_usa_entero() {
        let papel = Papel {
            imprimible: (500, 700),
            borde: (0, 0),
            total: (0, 0),
            ppp: (200, 200),
        };
        assert_eq!(papel.hueco(), (0, 0, 500, 700));
    }
}
