//! Conecta el sonido que fabrican las páginas (Web Audio) con los altavoces.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use medios::Salida;
use servo_media::audio::block::{Chunk, FRAMES_PER_BLOCK_USIZE};
use servo_media::audio::context::{AudioContext, AudioContextOptions};
use servo_media::audio::decoder::{
    AudioDecoder, AudioDecoderCallbacks, AudioDecoderError, AudioDecoderOptions,
};
use servo_media::audio::render_thread::{AudioRenderThreadMsg, SinkEosCallback};
use servo_media::audio::sink::{AudioSink, AudioSinkError};
use servo_media::audio::{AudioBackend, AudioStreamReader};
use servo_media::streams::MediaSocket;
use servo_media::streams::registry::MediaStreamId;
use servo_media::ClientContextId;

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
        _: MediaStreamId,
        _: f32,
    ) -> Result<Box<dyn AudioStreamReader + Send>, AudioSinkError> {
        Err(AudioSinkError::Backend("no hay micrófono".into()))
    }
}

#[derive(Default)]
struct Altavoz(OnceLock<Salida>);

impl Altavoz {
    fn salida(&self) -> Result<&Salida, AudioSinkError> {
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
            .set(Salida::nueva(frecuencia, mudo, avisar))
            .map_err(|_| AudioSinkError::StateChangeFailed)
    }

    fn init_stream(&self, _: u8, _: f32, _: Box<dyn MediaSocket>) -> Result<(), AudioSinkError> {
        Err(AudioSinkError::StateChangeFailed)
    }

    fn play(&self) -> Result<(), AudioSinkError> {
        self.salida()?.tocar();
        Ok(())
    }

    fn stop(&self) -> Result<(), AudioSinkError> {
        self.salida()?.parar();
        Ok(())
    }

    fn has_enough_data(&self) -> bool {
        self.salida().is_ok_and(Salida::lleno)
    }

    fn push_data(&self, mut trozo: Chunk) -> Result<(), AudioSinkError> {
        let salida = self.salida()?;
        match trozo.blocks.first_mut() {
            Some(bloque) if !bloque.is_silence() => {
                bloque.explicit_repeat();
                let izquierdo = bloque.data_chan(0);
                let derecho = bloque.data_chan(u8::from(bloque.chan_count() > 1));
                salida.llegar(izquierdo.iter().zip(derecho).flat_map(|(i, d)| [*i, *d]));
            },
            _ => salida.llegar([0.; FRAMES_PER_BLOCK_USIZE * 2]),
        }
        Ok(())
    }

    fn set_eos_callback(&self, _: SinkEosCallback) {}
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
