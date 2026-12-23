//! Conecta el sonido que fabrican las páginas (Web Audio) con los altavoces.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use medios::{Canal, Salida};
use servo_malloc_size_of::{MallocSizeOf, MallocSizeOfOps};
use servo_media::audio::block::{Block, Chunk, FRAMES_PER_BLOCK_USIZE};
use servo_media::audio::context::{AudioContext, AudioContextOptions};
use servo_media::audio::decoder::{
    AudioDecoder, AudioDecoderCallbacks, AudioDecoderError, AudioDecoderOptions,
};
use servo_media::audio::render_thread::{AudioRenderThreadMsg, SinkEosCallback};
use servo_media::audio::sink::{AudioSink, AudioSinkError};
use servo_media::audio::{AudioBackend, AudioStreamReader};
use servo_media::streams::registry::{
    MediaStreamId, get_stream, register_stream, unregister_stream,
};
use servo_media::streams::{MediaSocket, MediaStream, MediaStreamType};
use servo_media::ClientContextId;

use crate::video::bloquear;

pub fn contexto(
    pagina: &ClientContextId,
    opciones: AudioContextOptions,
) -> Result<AudioContext, AudioSinkError> {
    static SIGUIENTE: AtomicUsize = AtomicUsize::new(1);
    let id = SIGUIENTE.fetch_add(1, Ordering::Relaxed);
    // Nadie escucha los avisos de cierre: basta con que el contexto deje de existir.
    let avisos = Arc::new(Mutex::new(mpsc::channel().0));
    AudioContext::new::<SonidoWeb>(id, pagina, avisos, opciones)
}

struct SonidoWeb;

impl AudioBackend for SonidoWeb {
    type Sink = Altavoz;

    fn make_decoder() -> Box<dyn AudioDecoder> {
        Box::new(Descodificador)
    }

    fn make_sink() -> Result<Altavoz, AudioSinkError> {
        Ok(Altavoz::default())
    }

    fn make_streamreader(
        id: MediaStreamId,
        ritmo: f32,
    ) -> Result<Box<dyn AudioStreamReader + Send>, AudioSinkError> {
        let corriente = get_stream(&id);
        let corriente = corriente.as_ref().map(|corriente| bloquear(corriente));
        let canal = corriente
            .as_ref()
            .and_then(|corriente| corriente.as_any().downcast_ref::<Arc<Canal>>())
            .ok_or_else(|| AudioSinkError::Backend("no hay micrófono".into()))?;
        let cola = Arc::<Mutex<VecDeque<f32>>>::default();
        let escucha = Arc::downgrade(&cola);
        let ritmo = ritmo.round() as u32;
        canal.escuchar(Box::new(move |otro, muestras| {
            let Some(cola) = escucha.upgrade() else {
                return false;
            };
            let mut cola = bloquear(&cola);
            // Cada contexto va por su cuenta: si uno se para, el otro no acumula sin fin.
            if otro == ritmo && cola.len() < ritmo as usize {
                cola.extend(muestras);
            }
            true
        }));
        Ok(Box::new(Escucha(cola)))
    }
}

/// Lo que devuelve `createMediaStreamDestination()`: un sonido que no va a los altavoces, sino a quien
/// lo quiera (grabarlo, por ejemplo).
struct Corriente {
    id: MediaStreamId,
    canal: Arc<Canal>,
}

impl MediaStream for Corriente {
    /// El `Arc<Canal>`: es lo que entiende el motor, que no conoce este tipo.
    fn as_any(&self) -> &dyn Any {
        &self.canal
    }

    fn as_mut_any(&mut self) -> &mut dyn Any {
        &mut self.canal
    }

    fn set_id(&mut self, id: MediaStreamId) {
        self.id = id;
    }

    fn ty(&self) -> MediaStreamType {
        MediaStreamType::Audio
    }
}

/// El extremo por el que entra el sonido en una `Corriente`. Al soltarlo, deja de existir.
struct Entrada {
    id: MediaStreamId,
    canal: Arc<Canal>,
}

impl MediaSocket for Entrada {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl MallocSizeOf for Entrada {
    fn size_of(&self, _: &mut MallocSizeOfOps) -> usize {
        0
    }
}

impl Drop for Entrada {
    fn drop(&mut self) {
        unregister_stream(&self.id);
    }
}

pub fn corriente() -> (Box<dyn MediaSocket>, MediaStreamId) {
    let canal = Arc::<Canal>::default();
    let id = register_stream(Arc::new(Mutex::new(Corriente {
        id: MediaStreamId::new(),
        canal: canal.clone(),
    })));
    (Box::new(Entrada { id, canal }), id)
}

/// Lee una `Corriente` desde otro sitio de Web Audio (`createMediaStreamSource()`).
struct Escucha(Arc<Mutex<VecDeque<f32>>>);

impl AudioStreamReader for Escucha {
    fn pull(&self) -> Block {
        let mut bloque = Block::for_channels_explicit(2);
        let mut cola = bloquear(&self.0);
        if cola.len() >= FRAMES_PER_BLOCK_USIZE * 2 {
            for (i, muestra) in cola.drain(..FRAMES_PER_BLOCK_USIZE * 2).enumerate() {
                bloque.data_chan_mut((i % 2) as u8)[i / 2] = muestra;
            }
        }
        bloque
    }

    fn start(&self) {}

    fn stop(&self) {}
}

enum Destino {
    Altavoces(Salida),
    Corriente { ritmo: u32, entrada: Box<dyn MediaSocket> },
}

#[derive(Default)]
struct Altavoz(OnceLock<Destino>);

impl Altavoz {
    fn destino(&self) -> Result<&Destino, AudioSinkError> {
        self.0.get().ok_or(AudioSinkError::StateChangeFailed)
    }
}

impl AudioSink for Altavoz {
    fn init(
        &self,
        frecuencia: f32,
        hilo: Sender<AudioRenderThreadMsg>,
    ) -> Result<(), AudioSinkError> {
        let avisar = Box::new(move || {
            let _ = hilo.send(AudioRenderThreadMsg::SinkNeedData);
        });
        // Las pruebas automáticas no deben hacer ruido.
        let mudo = cfg!(feature = "pruebas");
        self.0
            .set(Destino::Altavoces(Salida::nueva(frecuencia, mudo, avisar)))
            .map_err(|_| AudioSinkError::StateChangeFailed)
    }

    fn init_stream(
        &self,
        _: u8,
        ritmo: f32,
        entrada: Box<dyn MediaSocket>,
    ) -> Result<(), AudioSinkError> {
        let ritmo = ritmo.round() as u32;
        self.0
            .set(Destino::Corriente { ritmo, entrada })
            .map_err(|_| AudioSinkError::StateChangeFailed)
    }

    fn play(&self) -> Result<(), AudioSinkError> {
        if let Destino::Altavoces(salida) = self.destino()? {
            salida.tocar();
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), AudioSinkError> {
        if let Destino::Altavoces(salida) = self.destino()? {
            salida.parar();
        }
        Ok(())
    }

    fn has_enough_data(&self) -> bool {
        matches!(self.destino(), Ok(Destino::Altavoces(salida)) if salida.lleno())
    }

    fn push_data(&self, mut trozo: Chunk) -> Result<(), AudioSinkError> {
        let salida = match self.destino()? {
            Destino::Altavoces(salida) => salida,
            Destino::Corriente { ritmo, entrada } => {
                let entrada = entrada.as_any().downcast_ref::<Entrada>();
                if let Some(Entrada { canal, .. }) = entrada &&
                    canal.hay_alguien()
                {
                    canal.llegar(*ritmo, &estereo(&mut trozo));
                }
                return Ok(());
            },
        };
        salida.llegar(estereo(&mut trozo));
        Ok(())
    }

    fn set_eos_callback(&self, _: SinkEosCallback) {}
}

/// Las muestras del bloque, intercaladas.
fn estereo(trozo: &mut Chunk) -> [f32; FRAMES_PER_BLOCK_USIZE * 2] {
    let mut muestras = [0.; FRAMES_PER_BLOCK_USIZE * 2];
    if let Some(bloque) = trozo.blocks.first_mut() &&
        !bloque.is_silence()
    {
        bloque.explicit_repeat();
        let izquierdo = bloque.data_chan(0);
        let derecho = bloque.data_chan(u8::from(bloque.chan_count() > 1));
        for (sitio, (i, d)) in muestras.chunks_exact_mut(2).zip(izquierdo.iter().zip(derecho)) {
            sitio.copy_from_slice(&[*i, *d]);
        }
    }
    muestras
}

struct Descodificador;

impl AudioDecoder for Descodificador {
    fn decode(
        &self,
        datos: Vec<u8>,
        avisos: AudioDecoderCallbacks,
        opciones: Option<AudioDecoderOptions>,
    ) {
        let frecuencia = opciones.unwrap_or_default().sample_rate;
        match medios::descodificar(&datos, frecuencia) {
            Ok(canales) => {
                avisos.ready(canales.len() as u32);
                for (i, canal) in canales.into_iter().enumerate() {
                    avisos.progress(Box::new(canal), 1 << i);
                }
                avisos.eos();
            },
            Err(error) => {
                log::debug!("Sonido que no se puede descodificar: {error}");
                avisos.error(AudioDecoderError::InvalidMediaFormat);
            },
        }
    }
}
