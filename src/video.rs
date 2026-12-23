//! Conecta el reproductor de Windows (`medios`) con los `<video>` y `<audio>` de Servo.
//!
//! Servo viene con un reproductor vacío; este lo sustituye. El sonido que fabrica la
//! página va por `sonido`, y lo que aún no se usa (videollamadas) sigue yendo al vacío.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use medios::{Fotograma, Motor, Oyente, Pista};
use servo_base::generic_channel::{self, GenericCallback};
use servo_malloc_size_of::{MallocSizeOf, MallocSizeOfOps};
use servo_media::audio::context::{AudioContext, AudioContextOptions, ProcessingState};
use servo_media::audio::sink::AudioSinkError;
use servo_media::player::audio::AudioRenderer;
use servo_media::player::context::PlayerGLContext;
use servo_media::player::metadata::Metadata;
use servo_media::player::video::{Buffer, VideoFrame, VideoFrameData, VideoFrameRenderer};
use servo_media::player::{
    PlaybackState, Player, PlayerError, PlayerEvent, SeekLock, StreamType,
};
use servo_media::streams::capture::MediaTrackConstraintSet;
use servo_media::streams::device_monitor::MediaDeviceMonitor;
use servo_media::streams::registry::MediaStreamId;
use servo_media::streams::{MediaOutput, MediaSocket, MediaStreamType};
use servo_media::webrtc::{WebRtcController, WebRtcSignaller};
use servo_media::{
    Backend, ClientContextId, MediaInstance, MediaInstanceError, ServoMedia, SupportsMediaType,
};
use servo_media_dummy::DummyBackend;

/// Hay que llamarlo antes de crear el motor: Servo se queda con el primero que llega.
pub fn preparar() {
    ServoMedia::init_with_backend(|| Box::new(Reproductores::default()));
    // Espera a que quede puesto.
    let _ = ServoMedia::get();
}

pub fn bloquear<T: ?Sized>(cerrojo: &Mutex<T>) -> MutexGuard<'_, T> {
    cerrojo.lock().unwrap_or_else(PoisonError::into_inner)
}

type De<T> = (ClientContextId, Weak<T>);

#[derive(Default)]
struct Reproductores {
    /// Los vivos de cada página, para pararlos todos a la vez al salir de ella.
    vivos: Mutex<Vec<De<Control>>>,
    sonidos: Mutex<Vec<De<Mutex<AudioContext>>>>,
}

/// Los de una página. De paso, olvida los que ya no existen.
fn vivos_de<T>(lista: &Mutex<Vec<De<T>>>, pagina: &ClientContextId) -> Vec<Arc<T>> {
    let mut lista = bloquear(lista);
    lista.retain(|(_, uno)| uno.strong_count() > 0);
    lista
        .iter()
        .filter(|(id, _)| id == pagina)
        .filter_map(|(_, uno)| uno.upgrade())
        .collect()
}

impl Reproductores {
    fn de(&self, pagina: &ClientContextId) -> Vec<Arc<Control>> {
        vivos_de(&self.vivos, pagina)
    }
}

impl Backend for Reproductores {
    fn create_player(
        &self,
        pagina: &ClientContextId,
        _: StreamType,
        avisar: GenericCallback<PlayerEvent>,
        imagen: Option<Arc<Mutex<dyn VideoFrameRenderer>>>,
        _: Option<Arc<Mutex<dyn AudioRenderer>>>,
        _: Box<dyn PlayerGLContext>,
    ) -> Arc<Mutex<dyn Player>> {
        static SIGUIENTE: AtomicUsize = AtomicUsize::new(1);
        let id = SIGUIENTE.fetch_add(1, Ordering::Relaxed);
        let con_imagen = imagen.is_some();
        let puente = Arc::new(Puente {
            motor: Mutex::new(Weak::new()),
            avisar: Mutex::new(avisar),
            imagen,
            destino: Mutex::new(None),
        });
        let motor = match Motor::nuevo(con_imagen, puente.clone()) {
            Ok(motor) => Some(Arc::new(motor)),
            Err(error) => {
                puente.fallo(format!("no se ha podido crear el reproductor: {error}"));
                None
            },
        };
        if let Some(motor) = &motor {
            *bloquear(&puente.motor) = Arc::downgrade(motor);
            medios::registrar(id, motor);
            // Las pruebas automáticas no deben hacer ruido.
            if cfg!(feature = "pruebas") {
                let _ = motor.silenciar(true);
            }
        }
        let control = Arc::new(Control {
            id,
            motor,
            puente: puente.clone(),
            suspendido: AtomicBool::new(false),
        });
        bloquear(&self.vivos).push((*pagina, Arc::downgrade(&control)));
        // Servo no entrega datos hasta que se le piden.
        puente.enviar(PlayerEvent::NeedData);
        Arc::new(Mutex::new(Reproductor(control)))
    }

    fn can_play_type(&self, tipo: &str) -> SupportsMediaType {
        match medios::admite(tipo) {
            Some(true) => SupportsMediaType::Probably,
            Some(false) => SupportsMediaType::Maybe,
            None => SupportsMediaType::No,
        }
    }

    fn mute(&self, pagina: &ClientContextId, si: bool) {
        for control in self.de(pagina) {
            let _ = control.silenciar(si);
        }
        for sonido in vivos_de(&self.sonidos, pagina) {
            let _ = bloquear(&sonido).mute(si);
        }
    }

    fn suspend(&self, pagina: &ClientContextId) {
        for control in self.de(pagina) {
            control.suspender();
        }
        for sonido in vivos_de(&self.sonidos, pagina) {
            let _ = MediaInstance::suspend(&*bloquear(&sonido));
        }
    }

    fn resume(&self, pagina: &ClientContextId) {
        for control in self.de(pagina) {
            control.reanudar();
        }
        for sonido in vivos_de(&self.sonidos, pagina) {
            let sonido = bloquear(&sonido);
            // Solo lo que sonaba: la página puede tenerlo parado a propósito.
            if sonido.state() == ProcessingState::Running {
                let _ = MediaInstance::resume(&*sonido);
            }
        }
    }

    fn create_audiostream(&self) -> MediaStreamId {
        DummyBackend.create_audiostream()
    }

    fn create_videostream(&self) -> MediaStreamId {
        DummyBackend.create_videostream()
    }

    fn create_stream_output(&self) -> Box<dyn MediaOutput> {
        DummyBackend.create_stream_output()
    }

    fn create_stream_and_socket(
        &self,
        tipo: MediaStreamType,
    ) -> (Box<dyn MediaSocket>, MediaStreamId) {
        match tipo {
            MediaStreamType::Audio => crate::sonido::corriente(),
            MediaStreamType::Video => DummyBackend.create_stream_and_socket(tipo),
        }
    }

    fn create_audioinput_stream(&self, peticion: MediaTrackConstraintSet) -> Option<MediaStreamId> {
        DummyBackend.create_audioinput_stream(peticion)
    }

    fn create_videoinput_stream(&self, peticion: MediaTrackConstraintSet) -> Option<MediaStreamId> {
        DummyBackend.create_videoinput_stream(peticion)
    }

    fn create_audio_context(
        &self,
        pagina: &ClientContextId,
        opciones: AudioContextOptions,
    ) -> Result<Arc<Mutex<AudioContext>>, AudioSinkError> {
        let contexto = Arc::new(Mutex::new(crate::sonido::contexto(pagina, opciones)?));
        let mut sonidos = bloquear(&self.sonidos);
        sonidos.retain(|(_, uno)| uno.strong_count() > 0);
        sonidos.push((*pagina, Arc::downgrade(&contexto)));
        Ok(contexto)
    }

    fn create_webrtc(&self, avisos: Box<dyn WebRtcSignaller>) -> WebRtcController {
        DummyBackend.create_webrtc(avisos)
    }

    fn get_device_monitor(&self) -> Box<dyn MediaDeviceMonitor> {
        DummyBackend.get_device_monitor()
    }
}

/// Lleva a Servo lo que cuenta el reproductor.
struct Puente {
    motor: Mutex<Weak<Motor>>,
    avisar: Mutex<GenericCallback<PlayerEvent>>,
    imagen: Option<Arc<Mutex<dyn VideoFrameRenderer>>>,
    /// Adónde ha pedido saltar la página. Windows se para en el fotograma más cercano,
    /// pero la página espera que se le responda con lo que pidió.
    destino: Mutex<Option<f64>>,
}

impl Puente {
    fn enviar(&self, suceso: PlayerEvent) {
        // Solo falla si la página ya no existe.
        let _ = bloquear(&self.avisar).send(suceso);
    }

    fn motor(&self) -> Option<Arc<Motor>> {
        bloquear(&self.motor).upgrade()
    }
}

struct Pixeles(Arc<Vec<u8>>);

impl MallocSizeOf for Pixeles {
    fn size_of(&self, _: &mut MallocSizeOfOps) -> usize {
        self.0.len()
    }
}

impl Buffer for Pixeles {
    fn to_vec(&self) -> Option<VideoFrameData> {
        Some(VideoFrameData::Raw(self.0.clone()))
    }
}

/// `None` si es un directo, que no tiene final.
fn duracion(segundos: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(segundos).ok()
}

impl Oyente for Puente {
    fn pista(&self, pista: Pista) {
        let (ancho, alto) = pista.video.unwrap_or_default();
        let una = |hay: bool| if hay { vec![String::new()] } else { Vec::new() };
        let final_conocido = duracion(pista.duracion);
        self.enviar(PlayerEvent::MetadataUpdated(Metadata {
            is_live: final_conocido.is_none(),
            duration: final_conocido,
            width: ancho,
            height: alto,
            format: String::new(),
            is_seekable: true,
            video_tracks: una(pista.video.is_some()),
            audio_tracks: una(pista.audio),
            title: None,
        }));
    }

    fn duracion(&self, segundos: f64) {
        self.enviar(PlayerEvent::DurationChanged(duracion(segundos)));
    }

    fn fotograma(&self, fotograma: Fotograma) {
        let Some(imagen) = &self.imagen else {
            return;
        };
        let pixeles = Arc::new(Pixeles(Arc::new(fotograma.datos)));
        let Some(cuadro) = VideoFrame::new(fotograma.ancho as i32, fotograma.alto as i32, pixeles)
        else {
            return;
        };
        bloquear(imagen).render(cuadro);
        self.enviar(PlayerEvent::VideoFrameUpdated);
    }

    fn posicion(&self, segundos: f64) {
        self.enviar(PlayerEvent::PositionChanged(segundos));
    }

    fn reproduciendo(&self, si: bool) {
        self.enviar(PlayerEvent::StateChanged(if si {
            PlaybackState::Playing
        } else {
            PlaybackState::Paused
        }));
    }

    fn esperando(&self) {
        self.enviar(PlayerEvent::StateChanged(PlaybackState::Buffering));
    }

    fn puede_seguir(&self) {
        self.reproduciendo(self.motor().is_some_and(|motor| !motor.en_pausa()));
    }

    fn saltado(&self, segundos: f64) {
        let pedido = bloquear(&self.destino).take();
        self.enviar(PlayerEvent::SeekDone(pedido.unwrap_or(segundos)));
    }

    fn terminado(&self) {
        self.enviar(PlayerEvent::EndOfStream);
    }

    fn fallo(&self, motivo: String) {
        // A la página solo le llega que ha fallado.
        log::warn!("No se puede reproducir: {motivo}");
        self.enviar(PlayerEvent::Error(motivo));
    }

    fn pedir_desde(&self, byte: u64) {
        let Some((candado, respuesta)) = generic_channel::channel() else {
            return;
        };
        let motor = bloquear(&self.motor).clone();
        let avisar = bloquear(&self.avisar).clone();
        self.enviar(PlayerEvent::SeekData(
            byte,
            SeekLock {
                lock_channel: candado,
            },
        ));
        // La página se queda esperando el acuse de recibo, así que hace falta otro hilo.
        let hilo = std::thread::Builder::new()
            .name("video-salto".into())
            .spawn(move || {
                let Ok((bien, acuse)) = respuesta.recv() else {
                    // La página ha desaparecido o ha cambiado de vídeo.
                    if let Some(motor) = motor.upgrade() {
                        motor.confirmar(byte, false);
                    }
                    return;
                };
                if let Some(motor) = motor.upgrade() {
                    motor.confirmar(byte, bien);
                }
                let _ = acuse.send(());
                let _ = avisar.send(PlayerEvent::NeedData);
            });
        if let Err(error) = hilo {
            log::warn!("No se ha podido seguir descargando el vídeo: {error}");
        }
    }
}

struct Control {
    id: usize,
    motor: Option<Arc<Motor>>,
    puente: Arc<Puente>,
    /// Sonaba cuando se salió de la página.
    suspendido: AtomicBool,
}

impl Control {
    fn silenciar(&self, si: bool) -> Result<(), PlayerError> {
        self.hacer(|motor| motor.silenciar(si || cfg!(feature = "pruebas")))
    }

    fn suspender(&self) {
        if let Some(motor) = &self.motor
            && !motor.en_pausa()
        {
            self.suspendido.store(true, Ordering::SeqCst);
            let _ = motor.pausar();
        }
    }

    fn reanudar(&self) {
        if self.suspendido.swap(false, Ordering::SeqCst)
            && let Some(motor) = &self.motor
        {
            let _ = motor.reproducir();
        }
    }

    fn hacer<E: std::fmt::Display>(
        &self,
        orden: impl FnOnce(&Motor) -> Result<(), E>,
    ) -> Result<(), PlayerError> {
        match &self.motor {
            Some(motor) => orden(motor).map_err(|e| PlayerError::Backend(e.to_string())),
            None => Ok(()),
        }
    }
}

struct Reproductor(Arc<Control>);

impl Drop for Reproductor {
    fn drop(&mut self) {
        if let Some(motor) = &self.0.motor {
            motor.cerrar();
        }
    }
}

impl MallocSizeOf for Reproductor {
    fn size_of(&self, _: &mut MallocSizeOfOps) -> usize {
        0
    }
}

impl MediaInstance for Reproductor {
    fn get_id(&self) -> usize {
        self.0.id
    }

    fn mute(&self, si: bool) -> Result<(), MediaInstanceError> {
        self.0.silenciar(si).map_err(|_| MediaInstanceError)
    }

    fn suspend(&self) -> Result<(), MediaInstanceError> {
        self.0.suspender();
        Ok(())
    }

    fn resume(&self) -> Result<(), MediaInstanceError> {
        self.0.reanudar();
        Ok(())
    }
}

fn tramos(tramos: Vec<(f64, f64)>) -> Vec<Range<f64>> {
    tramos
        .into_iter()
        .map(|(desde, hasta)| desde..hasta)
        .collect()
}

impl Player for Reproductor {
    fn play(&self) -> Result<(), PlayerError> {
        self.0.hacer(Motor::reproducir)
    }

    fn pause(&self) -> Result<(), PlayerError> {
        self.0.suspendido.store(false, Ordering::SeqCst);
        self.0.hacer(Motor::pausar)
    }

    fn paused(&self) -> bool {
        self.0.motor.as_ref().is_none_or(|motor| motor.en_pausa())
    }

    fn can_resume(&self) -> bool {
        self.0.motor.is_some()
    }

    fn stop(&self) -> Result<(), PlayerError> {
        if let Some(motor) = &self.0.motor {
            motor.cerrar();
        }
        Ok(())
    }

    fn seek(&self, segundos: f64) -> Result<(), PlayerError> {
        *bloquear(&self.0.puente.destino) = Some(segundos);
        self.0.hacer(|motor| motor.saltar(segundos))
    }

    fn seekable(&self) -> Vec<Range<f64>> {
        self.0
            .motor
            .as_ref()
            .map(|motor| tramos(motor.saltable()))
            .unwrap_or_default()
    }

    fn set_mute(&self, si: bool) -> Result<(), PlayerError> {
        self.0.silenciar(si)
    }

    fn muted(&self) -> bool {
        self.0.motor.as_ref().is_some_and(|motor| motor.silenciado())
    }

    fn set_volume(&self, volumen: f64) -> Result<(), PlayerError> {
        self.0.hacer(|motor| motor.poner_volumen(volumen))
    }

    fn volume(&self) -> f64 {
        self.0.motor.as_ref().map_or(1., |motor| motor.volumen())
    }

    fn set_input_size(&self, bytes: u64) -> Result<(), PlayerError> {
        if let Some(motor) = &self.0.motor {
            motor.tamano(bytes);
        }
        Ok(())
    }

    fn set_seekable(&self, si: bool) -> Result<(), PlayerError> {
        if let Some(motor) = &self.0.motor {
            motor.con_partes(si);
        }
        Ok(())
    }

    fn set_download_buffering_enabled(&self, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }

    fn set_playback_rate(&self, velocidad: f64) -> Result<(), PlayerError> {
        self.0.hacer(|motor| motor.poner_velocidad(velocidad))
    }

    fn playback_rate(&self) -> f64 {
        self.0.motor.as_ref().map_or(1., |motor| motor.velocidad())
    }

    fn push_data(&self, datos: Vec<u8>) -> Result<(), PlayerError> {
        match &self.0.motor {
            Some(motor) if !motor.llegar(datos) => Err(PlayerError::EnoughData),
            _ => Ok(()),
        }
    }

    fn end_of_stream(&self) -> Result<(), PlayerError> {
        if let Some(motor) = &self.0.motor {
            motor.fin_de_datos();
        }
        Ok(())
    }

    fn buffered(&self) -> Vec<Range<f64>> {
        self.0
            .motor
            .as_ref()
            .map(|motor| tramos(motor.guardado()))
            .unwrap_or_default()
    }

    fn set_stream(&self, _: &MediaStreamId, _: bool) -> Result<(), PlayerError> {
        Err(PlayerError::SetStreamFailed)
    }

    fn render_use_gl(&self) -> bool {
        false
    }

    // Windows elige solo la pista principal de imagen y de sonido.
    fn set_audio_track(&self, _: i32, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }

    fn set_video_track(&self, _: i32, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }
}
