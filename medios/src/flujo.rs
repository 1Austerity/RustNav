//! Los datos de un vídeo normal (un solo archivo), tal como los pide Windows.
//!
//! La descarga la hace el navegador, con sus permisos, sus cookies y su bloqueador;
//! Windows no toca la red. Aquí se guardan los trozos que llegan y se entregan cuando
//! Windows los lee. Si pide una parte que no está, se avisa para descargar desde ahí.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL};
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{BOOL, Error, IUnknown, Interface, Ref, Result, implement};

use crate::Libre;

/// Si falta menos de esto para llegar a lo pedido, se espera en vez de saltar.
const SALTO_MINIMO: u64 = 512 * 1024;
/// Datos por delante de la lectura con los que se deja de descargar…
const ADELANTO_MAXIMO: u64 = 24 * 1024 * 1024;
/// …y con los que se vuelve a empezar.
const ADELANTO_MINIMO: u64 = 8 * 1024 * 1024;
/// Lo que se descarga de un vídeo que nadie ha puesto en marcha.
const ADELANTO_PARADO: u64 = 3 * 1024 * 1024;
/// Memoria máxima por vídeo. Al pasarla se olvida lo más lejano a la lectura.
const MEMORIA_MAXIMA: u64 = 64 * 1024 * 1024;

struct Lectura {
    posicion: u64,
    destino: *mut u8,
    cuantos: usize,
    resultado: IMFAsyncResult,
}
// SAFETY: Windows mantiene vivo el destino hasta que se completa la lectura, y solo se
// escribe en él una vez, con el cerrojo del flujo tomado.
unsafe impl Send for Lectura {}

#[derive(Default)]
struct Estado {
    /// Trozos guardados por posición; nunca se solapan.
    trozos: BTreeMap<u64, Vec<u8>>,
    guardado: u64,
    /// Dónde irá el próximo trozo que llegue de la red.
    descarga: u64,
    /// Se ha pedido descargar desde otro punto y aún no se ha confirmado.
    pedida: Option<u64>,
    en_pausa: bool,
    total: Option<u64>,
    saltable: bool,
    con_partes: bool,
    /// Aún no se ha puesto en marcha: basta con el principio.
    sin_empezar: bool,
    cursor: u64,
    ultima_lectura: u64,
    pendientes: Vec<Lectura>,
    cerrado: bool,
}

impl Estado {
    /// Final de los datos seguidos que hay a partir de `desde`.
    fn hasta(&self, desde: u64) -> u64 {
        let mut fin = desde;
        while let Some((inicio, trozo)) = self.trozos.range(..=fin).next_back() {
            let final_trozo = inicio + trozo.len() as u64;
            if final_trozo <= fin {
                break;
            }
            fin = final_trozo;
        }
        fin
    }

    fn copiar(&self, desde: u64, destino: &mut [u8]) -> usize {
        let mut copiado = 0;
        while copiado < destino.len() {
            let posicion = desde + copiado as u64;
            let Some((inicio, trozo)) = self.trozos.range(..=posicion).next_back() else {
                break;
            };
            let Some(resto) = trozo.get((posicion - inicio) as usize..) else {
                break;
            };
            if resto.is_empty() {
                break;
            }
            let cuantos = resto.len().min(destino.len() - copiado);
            destino[copiado..copiado + cuantos].copy_from_slice(&resto[..cuantos]);
            copiado += cuantos;
        }
        copiado
    }

    fn guardar(&mut self, mut datos: Vec<u8>) {
        let mut posicion = self.descarga;
        self.descarga += datos.len() as u64;
        // Se salta lo que ya estaba guardado.
        let ya = self.hasta(posicion).min(self.descarga);
        datos.drain(..(ya - posicion) as usize);
        posicion = ya;
        while !datos.is_empty() {
            let siguiente = self.trozos.range(posicion..).next().map(|(i, t)| (*i, t.len()));
            let cabe = match siguiente {
                Some((inicio, _)) => (inicio - posicion).min(datos.len() as u64) as usize,
                None => datos.len(),
            };
            let resto = datos.split_off(cabe);
            if !datos.is_empty() {
                self.guardado += datos.len() as u64;
                self.trozos.insert(posicion, datos);
            }
            posicion += cabe as u64;
            datos = resto;
            if let Some((inicio, largo)) = siguiente &&
                inicio == posicion
            {
                let saltar = largo.min(datos.len());
                datos.drain(..saltar);
                posicion += largo as u64;
            }
        }
        self.podar();
    }

    fn podar(&mut self) {
        while self.guardado > MEMORIA_MAXIMA {
            let cerca = self.ultima_lectura;
            let distancia = |inicio: u64, largo: usize| {
                let fin = inicio + largo as u64;
                if fin <= cerca {
                    cerca - fin
                } else {
                    // Lo que viene por delante vale más que lo ya visto.
                    inicio.saturating_sub(cerca) / 2
                }
            };
            let Some(lejano) = self
                .trozos
                .iter()
                .max_by_key(|(inicio, trozo)| distancia(**inicio, trozo.len()))
                .map(|(inicio, _)| *inicio)
            else {
                return;
            };
            if let Some(trozo) = self.trozos.remove(&lejano) {
                self.guardado -= trozo.len() as u64;
            }
        }
    }
}

/// Lo que hay que hacer fuera del cerrojo.
#[derive(Default)]
struct Tareas {
    completas: Vec<(IMFAsyncResult, bool)>,
    pedir: Option<u64>,
}

type Pedir = dyn Fn(u64) + Send + Sync;

pub(crate) struct Datos {
    estado: Mutex<Estado>,
    pedir: Box<Pedir>,
}

impl Datos {
    /// `pedir` se llama cuando hay que descargar desde otra posición; debe acabar
    /// llamando a `confirmar`.
    pub fn nuevos(pedir: Box<Pedir>) -> Arc<Self> {
        Arc::new(Self {
            estado: Mutex::new(Estado {
                sin_empezar: true,
                ..Default::default()
            }),
            pedir,
        })
    }

    fn bloquear(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn revisar(estado: &mut Estado) -> Tareas {
        let mut tareas = Tareas::default();
        let fin = estado.total.unwrap_or(u64::MAX);
        let mut falta = None;
        for lectura in std::mem::take(&mut estado.pendientes) {
            let necesita = (lectura.posicion + lectura.cuantos as u64).min(fin);
            if estado.cerrado || lectura.posicion >= fin {
                tareas.completas.push((lectura.resultado, !estado.cerrado));
                continue;
            }
            if estado.hasta(lectura.posicion) >= necesita {
                let cuantos = (necesita - lectura.posicion) as usize;
                // SAFETY: ver `Lectura`.
                let destino =
                    unsafe { std::slice::from_raw_parts_mut(lectura.destino, cuantos) };
                estado.copiar(lectura.posicion, destino);
                estado.cursor = necesita;
                estado.ultima_lectura = necesita;
                tareas.completas.push((lectura.resultado, true));
                continue;
            }
            falta.get_or_insert(estado.hasta(lectura.posicion));
            estado.pendientes.push(lectura);
        }
        if estado.cerrado || estado.pedida.is_some() || !estado.saltable {
            return tareas;
        }
        let objetivo = match falta {
            Some(falta) => {
                let en_camino = !estado.en_pausa &&
                    estado.descarga <= falta &&
                    falta - estado.descarga <= SALTO_MINIMO;
                (!en_camino).then_some(falta)
            },
            // Nadie espera, pero queda poco por delante.
            None => {
                let hay = estado.hasta(estado.ultima_lectura);
                let por_delante = hay - estado.ultima_lectura;
                let minimo = if estado.sin_empezar { 0 } else { ADELANTO_MINIMO };
                (estado.en_pausa && por_delante < minimo && hay < fin).then_some(hay)
            },
        };
        if let Some(objetivo) = objetivo {
            estado.pedida = Some(objetivo);
            tareas.pedir = Some(objetivo);
        }
        tareas
    }

    fn hacer(&self, tareas: Tareas) {
        for (resultado, bien) in tareas.completas {
            unsafe {
                if !bien {
                    let _ = resultado.SetStatus(MF_E_SHUTDOWN);
                }
                let _ = MFInvokeCallback(&resultado);
            }
        }
        if let Some(posicion) = tareas.pedir {
            (self.pedir)(posicion);
        }
    }

    fn cambiar<R>(&self, cambio: impl FnOnce(&mut Estado) -> R) -> R {
        let (valor, tareas) = {
            let mut estado = self.bloquear();
            let valor = cambio(&mut estado);
            (valor, Self::revisar(&mut estado))
        };
        self.hacer(tareas);
        valor
    }

    /// Llega un trozo. Devuelve `false` si ya hay bastante y conviene parar.
    pub fn llegar(&self, datos: Vec<u8>) -> bool {
        self.cambiar(|estado| {
            // Es de la descarga anterior, que ya no interesa.
            if estado.pedida.is_some() || estado.cerrado || datos.is_empty() {
                return true;
            }
            estado.guardar(datos);
            let por_delante = estado
                .hasta(estado.ultima_lectura)
                .saturating_sub(estado.ultima_lectura);
            if estado.saltable && estado.con_partes && por_delante > if estado.sin_empezar { ADELANTO_PARADO } else { ADELANTO_MAXIMO }
            {
                estado.en_pausa = true;
            }
            !estado.en_pausa
        })
    }

    /// La descarga ha terminado: si no se sabía el tamaño, ya se sabe.
    pub fn terminar(&self) {
        self.cambiar(|estado| {
            if estado.pedida.is_none() {
                let descarga = estado.descarga;
                estado.total.get_or_insert(descarga);
                // No viene nada más: si falta algo habrá que pedirlo.
                estado.en_pausa = true;
            }
        });
    }

    pub fn empezar(&self) {
        self.cambiar(|estado| estado.sin_empezar = false);
    }

    pub fn con_partes(&self, si: bool) {
        self.bloquear().con_partes = si;
    }

    pub fn tamano(&self, total: u64) {
        self.cambiar(|estado| {
            if total > 0 {
                estado.total = Some(total);
                estado.saltable = true;
            }
        });
    }

    /// La descarga empieza de nuevo en `posicion`, o no se ha podido.
    pub fn confirmar(&self, posicion: u64, bien: bool) {
        self.cambiar(|estado| {
            estado.pedida = None;
            if bien {
                estado.descarga = posicion;
                estado.en_pausa = false;
            } else {
                estado.cerrado = true;
            }
        });
    }

    pub fn cerrar(&self) {
        self.cambiar(|estado| {
            estado.cerrado = true;
            estado.trozos.clear();
            estado.guardado = 0;
        });
    }

    /// Principio del archivo, para reconocer el formato.
    pub fn principio(&self) -> Vec<u8> {
        let estado = self.bloquear();
        let mut inicio = vec![0; 64];
        let cuantos = estado.copiar(0, &mut inicio);
        inicio.truncate(cuantos);
        inicio
    }

    /// El archivo completo, si ya ha llegado todo.
    pub fn entero(&self) -> Option<Vec<u8>> {
        let estado = self.bloquear();
        let total = estado.total.filter(|total| estado.hasta(0) >= *total)?;
        let mut datos = vec![0; total as usize];
        estado.copiar(0, &mut datos);
        Some(datos)
    }

    /// Parte del archivo descargada, como fracciones de 0 a 1.
    pub fn descargado(&self) -> Vec<(f64, f64)> {
        let estado = self.bloquear();
        let Some(total) = estado.total else {
            return Vec::new();
        };
        let mut partes: Vec<(u64, u64)> = Vec::new();
        for (inicio, trozo) in &estado.trozos {
            let fin = inicio + trozo.len() as u64;
            match partes.last_mut() {
                Some(ultima) if ultima.1 >= *inicio => ultima.1 = fin,
                _ => partes.push((*inicio, fin)),
            }
        }
        partes
            .into_iter()
            .map(|(a, b)| (a as f64 / total as f64, b as f64 / total as f64))
            .collect()
    }
}

/// La cara que ve Windows. No alarga la vida de los datos: los cierra el reproductor.
#[implement(IMFByteStream)]
pub(crate) struct Flujo {
    datos: Weak<Datos>,
    /// Lecturas sin esperar (`Read`): Windows casi nunca las usa.
    _libre: Libre<()>,
}

impl Flujo {
    pub fn nuevo(datos: &Arc<Datos>) -> IMFByteStream {
        Self {
            datos: Arc::downgrade(datos),
            _libre: Libre(()),
        }
        .into()
    }

    fn datos(&self) -> Result<Arc<Datos>> {
        self.datos.upgrade().ok_or_else(|| Error::from(MF_E_SHUTDOWN))
    }
}

/// Lo que hay que guardar de una lectura hasta `EndRead`.
#[implement(windows::Win32::System::Com::IAgileObject)]
struct Pedido {
    cuantos: u32,
}
impl windows::Win32::System::Com::IAgileObject_Impl for Pedido_Impl {}

impl IMFByteStream_Impl for Flujo_Impl {
    fn GetCapabilities(&self) -> Result<u32> {
        let datos = self.datos()?;
        let estado = datos.bloquear();
        let mut capacidades = MFBYTESTREAM_IS_READABLE | MFBYTESTREAM_DOES_NOT_USE_NETWORK;
        if estado.saltable {
            capacidades |= MFBYTESTREAM_IS_SEEKABLE | MFBYTESTREAM_HAS_SLOW_SEEK;
        }
        Ok(capacidades)
    }

    fn GetLength(&self) -> Result<u64> {
        Ok(self.datos()?.bloquear().total.unwrap_or(u64::MAX))
    }

    fn SetLength(&self, _: u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetCurrentPosition(&self) -> Result<u64> {
        Ok(self.datos()?.bloquear().cursor)
    }

    fn SetCurrentPosition(&self, posicion: u64) -> Result<()> {
        self.datos()?.bloquear().cursor = posicion;
        Ok(())
    }

    fn IsEndOfStream(&self) -> Result<BOOL> {
        let datos = self.datos()?;
        let estado = datos.bloquear();
        Ok(estado.total.is_some_and(|total| estado.cursor >= total).into())
    }

    fn Read(&self, destino: *mut u8, cuantos: u32, leidos: *mut u32) -> Result<()> {
        if destino.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let datos = self.datos()?;
        // Se espera a que lleguen, sin ocupar el procesador.
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let listo = datos.cambiar(|estado| {
                let fin = estado.total.unwrap_or(u64::MAX);
                let necesita = (estado.cursor + cuantos as u64).min(fin);
                if estado.cerrado {
                    return Err(Error::from(MF_E_SHUTDOWN));
                }
                if estado.cursor >= fin {
                    return Ok(Some(0));
                }
                if estado.hasta(estado.cursor) < necesita {
                    return Ok(None);
                }
                let n = (necesita - estado.cursor) as usize;
                // SAFETY: Windows garantiza `cuantos` bytes en `destino`.
                let destino = unsafe { std::slice::from_raw_parts_mut(destino, n) };
                estado.copiar(estado.cursor, destino);
                estado.cursor = necesita;
                estado.ultima_lectura = necesita;
                Ok(Some(n as u32))
            })?;
            if let Some(n) = listo {
                if !leidos.is_null() {
                    unsafe { *leidos = n };
                }
                return Ok(());
            }
            if std::time::Instant::now() > limite {
                return Err(E_FAIL.into());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn BeginRead(
        &self,
        destino: *mut u8,
        cuantos: u32,
        aviso: Ref<IMFAsyncCallback>,
        dato: Ref<IUnknown>,
    ) -> Result<()> {
        if destino.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let datos = self.datos()?;
        datos.cambiar(|estado| {
            let posicion = estado.cursor;
            let fin = estado.total.unwrap_or(u64::MAX);
            let servira = (posicion + cuantos as u64).min(fin).saturating_sub(posicion) as u32;
            let pedido: IUnknown = Pedido { cuantos: servira }.into();
            let resultado = unsafe { MFCreateAsyncResult(&pedido, aviso.as_ref(), dato.as_ref())? };
            estado.pendientes.push(Lectura {
                posicion,
                destino,
                cuantos: cuantos as usize,
                resultado,
            });
            Ok(())
        })
    }

    fn EndRead(&self, resultado: Ref<IMFAsyncResult>) -> Result<u32> {
        let resultado = resultado.ok()?;
        unsafe {
            resultado.GetStatus()?;
            let objeto = resultado.GetObject()?;
            let pedido: &Pedido = objeto
                .cast_object_ref::<Pedido>()
                .map_err(|_| Error::from(E_INVALIDARG))?;
            Ok(pedido.cuantos)
        }
    }

    fn Write(&self, _: *const u8, _: u32) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn BeginWrite(
        &self,
        _: *const u8,
        _: u32,
        _: Ref<IMFAsyncCallback>,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EndWrite(&self, _: Ref<IMFAsyncResult>) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn Seek(&self, origen: MFBYTESTREAM_SEEK_ORIGIN, salto: i64, _: u32) -> Result<u64> {
        let datos = self.datos()?;
        let mut estado = datos.bloquear();
        let base = if origen == msoCurrent { estado.cursor } else { 0 };
        let Some(posicion) = base.checked_add_signed(salto) else {
            return Err(E_INVALIDARG.into());
        };
        estado.cursor = posicion;
        Ok(posicion)
    }

    fn Flush(&self) -> Result<()> {
        Ok(())
    }

    fn Close(&self) -> Result<()> {
        if let Some(datos) = self.datos.upgrade() {
            datos.cerrar();
        }
        Ok(())
    }
}

/// Reconoce el formato por su contenido. Solo se aceptan los habituales de la web: los
/// lectores de formatos antiguos de Windows no quedan al alcance de una página.
pub(crate) fn extension(inicio: &[u8]) -> Option<&'static str> {
    let en = |desde: usize, marca: &[u8]| inicio.get(desde..desde + marca.len()) == Some(marca);
    Some(if en(4, b"ftyp") || en(4, b"styp") || en(4, b"moov") || en(4, b"moof") {
        "mp4"
    } else if en(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        "webm"
    } else if en(0, b"OggS") {
        "ogg"
    } else if en(0, b"fLaC") {
        "flac"
    } else if en(0, b"RIFF") && en(8, b"WAVE") {
        "wav"
    } else if en(0, b"ID3") {
        "mp3"
    } else if inicio.len() > 1 && inicio[0] == 0xFF && inicio[1] & 0xF6 == 0xF0 {
        "aac"
    } else if inicio.len() > 1 && inicio[0] == 0xFF && inicio[1] & 0xE0 == 0xE0 {
        "mp3"
    } else {
        return None;
    })
}


#[cfg(test)]
mod pruebas {
    use super::*;

    fn datos() -> Arc<Datos> {
        Datos::nuevos(Box::new(|_| {}))
    }

    #[test]
    fn guarda_y_une_trozos() {
        let d = datos();
        d.tamano(10);
        d.llegar(vec![0, 1, 2]);
        assert_eq!(d.bloquear().hasta(0), 3);
        d.bloquear().descarga = 6;
        d.llegar(vec![6, 7]);
        assert_eq!(d.bloquear().hasta(0), 3);
        // Rellena el hueco y pisa lo que ya estaba.
        d.bloquear().descarga = 2;
        d.llegar(vec![2, 3, 4, 5, 6, 7, 8, 9]);
        let mut todo = [0u8; 10];
        assert_eq!(d.bloquear().copiar(0, &mut todo), 10);
        assert_eq!(todo, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(d.bloquear().guardado, 10);
        assert_eq!(d.descargado(), vec![(0.0, 1.0)]);
    }

    #[test]
    fn para_cuando_hay_bastante() {
        let d = datos();
        d.tamano(1 << 30);
        d.con_partes(true);
        let mut vueltas = 0;
        while d.llegar(vec![0; 1 << 20]) {
            vueltas += 1;
            assert!(vueltas < 100);
        }
        assert!(d.bloquear().guardado <= MEMORIA_MAXIMA);
    }

    #[test]
    fn reconoce_formatos() {
        assert_eq!(extension(b"\0\0\0\x18ftypmp42"), Some("mp4"));
        assert_eq!(extension(&[0x1A, 0x45, 0xDF, 0xA3]), Some("webm"));
        assert_eq!(extension(&[0xFF, 0xFB, 0x90]), Some("mp3"));
        assert_eq!(extension(&[0xFF, 0xF1, 0x50]), Some("aac"));
        assert_eq!(extension(b"0&\xB2u\x8Ef\xCF\x11"), None);
        assert_eq!(extension(b""), None);
    }
}
