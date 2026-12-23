/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::borrow::Cow;
use std::cell::{Cell, OnceCell};
use std::cmp::min;
use std::collections::hash_map::Entry::{Occupied, Vacant};
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::{mem, thread_local};

use embedder_traits::resources::ResourceBytes;
use imsz::imsz_from_reader;
use log::{debug, error, warn};
use malloc_size_of::{MallocConditionalSizeOf, MallocSizeOf as MallocSizeOfTrait, MallocSizeOfOps};
use malloc_size_of_derive::MallocSizeOf;
use mime::Mime;
use net_traits::image_cache::{
    FontResolver, Image, ImageCache, ImageCacheFactory, ImageCacheResponseCallback,
    ImageCacheResponseMessage, ImageCacheResult, ImageLoadListener, ImageOrMetadataAvailable,
    ImageResponse, PendingImageId, RasterizationCompleteResponse, RasterizationResult, VectorImage, VectorNaturalSize,
};
use net_traits::request::CorsSettings;
use net_traits::{FetchResponseMsg, Metadata, NetworkError};
use paint_api::{CrossProcessPaintApi, ImageUpdate, SerializableImageData};
use parking_lot::Mutex;
use pixels::{CorsStatus, ImageFrame, ImageMetadata, PixelFormat, RasterImage, load_from_memory};
use profile_traits::mem::{Report, ReportKind};
use profile_traits::path;
use resvg::tiny_skia;
use resvg::usvg::{self, fontdb};
use rustc_hash::{FxHashMap, FxHashSet};
use servo_base::cross_process_instant::CrossProcessInstant;
use servo_base::id::{PipelineId, WebViewId};
use servo_base::threadpool::ThreadPool;
use servo_url::{ImmutableOrigin, ServoUrl};
use uuid::Uuid;
use webrender_api::ImageKey as WebRenderImageKey;
use webrender_api::units::DeviceIntSize;

use crate::image_cache::KeyCacheState::PipelineClosed;

const MAX_SVG_DEPTH: u32 = 500;

thread_local! {
    pub static SUPPRESS_ABORT_IN_PANIC_HOOK: Cell<bool> = const { Cell::new(false) };
}

/// Returns `true` if embedder's custom panic hook handler should *not* treat the panic
/// as a fatal error that requires termination of the engine.
///
/// This is needed to catch and silence panics in `resvg` crate. `servoshell
/// registers a custom panic hook that aborts the process in `hard_fail` mode
/// even when using `catch_unwind`.
pub fn should_panic_hook_suppress_termination() -> bool {
    SUPPRESS_ABORT_IN_PANIC_HOOK.get()
}

// We bake in rippy.png as a fallback, in case the embedder does not provide a broken
// image icon resource. This version is 229 bytes, so don't exchange it against
// something of higher resolution.
const FALLBACK_RIPPY: &[u8] = include_bytes!("resources/rippy.png");

/// The current SVG stack relies on `resvg` to provide the natural dimensions of
/// the SVG, which it automatically infers from the width/height/viewBox properties
/// of the SVG. Since these can be arbitrarily large, this can cause us to allocate
/// a pixmap with very large dimensions leading to the process being killed due to
/// memory exhaustion. For example, the `/css/css-transforms/perspective-svg-001.html`
/// test uses very large values for viewBox. Hence, we just clamp the maximum
/// width/height of the pixmap allocated for rasterization.
const MAX_SVG_PIXMAP_DIMENSION: u32 = 5000;

/// Cambio local de Oxido: memoria para los dibujos vectoriales que usan los lienzos.
const MAX_DIBUJOS_DE_LIENZO: usize = 64 * 1024 * 1024;

//
// TODO(gw): Remaining work on image cache:
//     * Make use of the prefetch support in various parts of the code.
//     * Profile time in GetImageIfAvailable - might be worth caching these
//       results per paint / layout.
//
// MAYBE(Yoric):
//     * For faster lookups, it might be useful to store the LoadKey in the
//       DOM once we have performed a first load.

// ======================================================================
// Helper functions.
// ======================================================================

/// Cambio local de Oxido: `usvg` no entiende `color(…)` y pinta en negro. Los dibujos de Figma lo
/// llevan detrás del color normal, así que se escribe como lo que es en sRGB.
fn colores_a_srgb(bytes: &[u8]) -> Cow<'_, [u8]> {
    const FUNCION: &str = "color(";
    let Ok(texto) = std::str::from_utf8(bytes) else {
        return Cow::Borrowed(bytes);
    };
    if !texto.contains(FUNCION) {
        return Cow::Borrowed(bytes);
    }
    let mut salida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(inicio) = resto.find(FUNCION) {
        let dentro = &resto[inicio + FUNCION.len()..];
        salida.push_str(&resto[..inicio]);
        match dentro
            .find(')')
            .and_then(|fin| Some((fin, color_srgb(&dentro[..fin])?)))
        {
            Some((fin, color)) => {
                salida.push_str(&color);
                resto = &dentro[fin + 1..];
            },
            None => {
                salida.push_str(FUNCION);
                resto = dentro;
            },
        }
    }
    salida.push_str(resto);
    Cow::Owned(salida.into_bytes())
}

/// El color de `color(espacio r g b / a)`, recortado a lo que admite sRGB.
fn color_srgb(argumentos: &str) -> Option<String> {
    let numero = |texto: &str| match texto.strip_suffix('%') {
        Some(parte) => parte.parse::<f32>().ok().map(|n| n / 100.),
        None if texto == "none" => Some(0.),
        None => texto.parse().ok(),
    };
    let (color, alfa) = match argumentos.split_once('/') {
        Some((color, alfa)) => (color, numero(alfa.trim())?),
        None => (argumentos, 1.),
    };
    let mut partes = color.split_whitespace();
    let espacio = partes.next()?;
    let mut canales = [0.; 3];
    for canal in &mut canales {
        *canal = numero(partes.next()?)?;
    }
    if partes.next().is_some() {
        return None;
    }
    let a_lineal = |c: f32| match c.abs() {
        v if v <= 0.04045 => c / 12.92,
        v => ((v + 0.055) / 1.055).powf(2.4).copysign(c),
    };
    let de_lineal = |c: f32| match c.abs() {
        v if v <= 0.003_130_8 => c * 12.92,
        v => (1.055 * v.powf(1. / 2.4) - 0.055).copysign(c),
    };
    let [r, g, b] = match espacio {
        "srgb" => canales,
        "srgb-linear" => canales.map(de_lineal),
        "display-p3" => {
            let [r, g, b] = canales.map(a_lineal);
            [
                1.224_940_2 * r - 0.224_940_4 * g,
                -0.042_056_95 * r + 1.042_057_1 * g,
                -0.019_637_55 * r - 0.078_636_05 * g + 1.098_273_6 * b,
            ]
            .map(de_lineal)
        },
        _ => return None,
    }
    .map(|c: f32| (c.clamp(0., 1.) * 255.).round() as u8);
    Some(if alfa >= 1. {
        format!("rgb({r},{g},{b})")
    } else {
        format!("rgba({r},{g},{b},{})", alfa.max(0.))
    })
}

#[cfg(test)]
mod pruebas_de_color {
    use super::{color_srgb, colores_a_srgb};

    #[test]
    fn se_pasan_a_srgb() {
        assert_eq!(color_srgb("srgb 1 0.5 0").as_deref(), Some("rgb(255,128,0)"));
        assert_eq!(color_srgb("display-p3 1 1 1").as_deref(), Some("rgb(255,255,255)"));
        // El mismo color que Figma escribe al lado: #E8D8BA.
        assert_eq!(
            color_srgb("display-p3 0.9100 0.8481 0.7300").as_deref(),
            Some("rgb(235,216,182)")
        );
        assert_eq!(color_srgb("srgb 0 0 0 / 50%").as_deref(), Some("rgba(0,0,0,0.5)"));
        assert_eq!(color_srgb("rec2020 1 0 0"), None);
    }

    #[test]
    fn lo_demas_queda_igual() {
        let entrada = b"<path style=\"fill:color(rec2020 1 0 0);stroke:color(srgb 1 1 1)\"/> color(";
        assert_eq!(
            &*colores_a_srgb(entrada),
            &b"<path style=\"fill:color(rec2020 1 0 0);stroke:rgb(255,255,255)\"/> color("[..]
        );
        assert_eq!(&*colores_a_srgb(b"\xff color("), b"\xff color(");
    }
}

/// Cambio local de Oxido: se lee aquí el XML, y no en `usvg`, para saber qué dice la raíz de su
/// tamaño y de su proporción.
fn parse_svg_document_in_memory(
    bytes: &[u8],
    cors_status: CorsStatus,
    usvg_options: Arc<usvg::Options>,
) -> Result<VectorImageData, &'static str> {
    let parse = || {
        let decompressed = bytes
            .starts_with(&[0x1f, 0x8b])
            .then(|| usvg::decompress_svgz(bytes))
            .transpose()?;
        let bytes = colores_a_srgb(decompressed.as_deref().unwrap_or(bytes));
        let text = std::str::from_utf8(&bytes).map_err(|_| usvg::Error::NotAnUtf8Str)?;
        let options = usvg::roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        };
        let document = usvg::roxmltree::Document::parse_with_options(text, options)
            .map_err(usvg::Error::ParsingFailed)?;
        let svg_tree = usvg::Tree::from_xmltree(&document, &usvg_options)?;
        let root = document.root_element();
        let natural_size = tamano_declarado(root).unwrap_or_else(|| {
            let (width, height) = (svg_tree.size().width(), svg_tree.size().height());
            VectorNaturalSize {
                width: Some(width),
                height: Some(height),
                ratio: Some(width / height),
            }
        });
        Ok(VectorImageData {
            svg_tree: Arc::new(svg_tree),
            cors_status,
            encaje: Encaje::de_la_raiz(root),
            natural_size,
        })
    };
    parse().map_err(|error: usvg::Error| {
        warn!("Error when parsing SVG data: {error}");
        "Not a valid SVG document"
    })
}

fn decode_bytes_sync(
    key: LoadKey,
    bytes: &[u8],
    cors: CorsStatus,
    content_type: Option<Mime>,
    usvg_options: Arc<usvg::Options>,
) -> DecoderMsg {
    let is_svg_document = content_type.is_some_and(|content_type| {
        (
            content_type.type_(),
            content_type.subtype(),
            content_type.suffix(),
        ) == (mime::IMAGE, mime::SVG, Some(mime::XML))
    });

    let image = if is_svg_document {
        parse_svg_document_in_memory(bytes, cors, usvg_options)
            .ok()
            .map(DecodedImage::Vector)
    } else {
        load_from_memory(bytes, cors).map(DecodedImage::Raster)
    };

    DecoderMsg { key, image }
}

fn set_webrender_image_key(
    paint_api: &CrossProcessPaintApi,
    image: &mut RasterImage,
    image_key: WebRenderImageKey,
) {
    if image.id.is_some() {
        return;
    }

    let (descriptor, ipc_shared_memory, should_be_cached) =
        image.webrender_image_descriptor_and_data_for_frame(0);
    let data = SerializableImageData::Raw(ipc_shared_memory);

    paint_api.add_image(image_key, descriptor, data, should_be_cached);
    image.id = Some(image_key);
}

// ======================================================================
// Aux structs and enums.
// ======================================================================

/// <https://html.spec.whatwg.org/multipage/#list-of-available-images>
type ImageKey = (ServoUrl, ImmutableOrigin, Option<CorsSettings>);

// Represents all the currently pending loads/decodings. For
// performance reasons, loads are indexed by a dedicated load key.
#[derive(Default, MallocSizeOf)]
struct AllPendingLoads {
    // The loads, indexed by a load key. Used during most operations,
    // for performance reasons.
    loads: FxHashMap<LoadKey, PendingLoad>,

    // Get a load key from its url and requesting origin. Used ony when starting and
    // finishing a load or when adding a new listener.
    url_to_load_key: HashMap<ImageKey, LoadKey>,

    // A counter used to generate instances of LoadKey
    keygen: LoadKeyGenerator,
}

impl AllPendingLoads {
    fn new() -> AllPendingLoads {
        AllPendingLoads {
            loads: FxHashMap::default(),
            url_to_load_key: HashMap::default(),
            keygen: LoadKeyGenerator::new(),
        }
    }

    // get a PendingLoad from its LoadKey.
    fn get_by_key_mut(&mut self, key: &LoadKey) -> Option<&mut PendingLoad> {
        self.loads.get_mut(key)
    }

    fn remove(&mut self, key: &LoadKey) -> Option<PendingLoad> {
        self.loads.remove(key).inspect(|pending_load| {
            self.url_to_load_key
                .remove(&(
                    pending_load.url.clone(),
                    pending_load.load_origin.clone(),
                    pending_load.cors_setting,
                ))
                .unwrap();
        })
    }

    fn get_cached(
        &mut self,
        url: ServoUrl,
        origin: &ImmutableOrigin,
        cors_status: Option<CorsSettings>,
    ) -> CacheResult<'_> {
        match self
            .url_to_load_key
            .entry((url.clone(), origin.clone(), cors_status))
        {
            Occupied(url_entry) => {
                let load_key = url_entry.get();
                CacheResult::Hit(*load_key, self.loads.get_mut(load_key).unwrap())
            },
            Vacant(url_entry) => {
                let load_key = self.keygen.next();
                url_entry.insert(load_key);

                let pending_load = PendingLoad::new(url, origin.clone(), cors_status);
                match self.loads.entry(load_key) {
                    Occupied(_) => unreachable!(),
                    Vacant(load_entry) => {
                        let mut_load = load_entry.insert(pending_load);
                        CacheResult::Miss(Some((load_key, mut_load)))
                    },
                }
            },
        }
    }
}

/// Result of accessing a cache.
enum CacheResult<'a> {
    /// The value was in the cache.
    Hit(LoadKey, &'a mut PendingLoad),
    /// The value was not in the cache and needed to be regenerated.
    Miss(Option<(LoadKey, &'a mut PendingLoad)>),
}

/// Represents an image that has completed loading.
/// Images that fail to load (due to network or decode
/// failure) are still stored here, so that they aren't
/// fetched again.
#[derive(MallocSizeOf)]
struct CompletedLoad {
    image_response: ImageResponse,
    id: PendingImageId,
}

impl CompletedLoad {
    fn new(image_response: ImageResponse, id: PendingImageId) -> CompletedLoad {
        CompletedLoad { image_response, id }
    }
}

#[derive(Clone, MallocSizeOf)]
struct VectorImageData {
    #[conditional_malloc_size_of]
    svg_tree: Arc<usvg::Tree>,
    cors_status: CorsStatus,
    /// Cambio local de Oxido: cómo encaja el dibujo si su caja tiene otra proporción.
    encaje: Encaje,
    #[ignore_malloc_size_of = "No reserva memoria"]
    natural_size: VectorNaturalSize,
}

/// Cambio local de Oxido: `preserveAspectRatio` de la raíz del SVG.
#[derive(Clone, Copy, MallocSizeOf, PartialEq)]
enum Encaje {
    Contener,
    Cubrir,
    Estirar,
}

impl Encaje {
    fn de_la_raiz(raiz: usvg::roxmltree::Node<'_, '_>) -> Self {
        match raiz.attribute("preserveAspectRatio") {
            Some(valor) if valor.contains("none") => Encaje::Estirar,
            Some(valor) if valor.contains("slice") => Encaje::Cubrir,
            Some(_) => Encaje::Contener,
            // Sin `viewBox` no hay proporción que respetar.
            None if !raiz.has_attribute("viewBox") => Encaje::Estirar,
            None => Encaje::Contener,
        }
    }
}

/// Cambio local de Oxido: el tamaño que declara la raíz del SVG. Nada si no declara `viewBox` y le
/// falta alguna medida: entonces vale lo que ocupe el dibujo.
/// <https://svgwg.org/svg2-draft/coords.html#SizingSVGInCSS>
fn tamano_declarado(raiz: usvg::roxmltree::Node<'_, '_>) -> Option<VectorNaturalSize> {
    let medida = |nombre| {
        let valor = raiz.attribute(nombre)?.trim();
        let unidades = [
            ("px", 1.),
            ("pt", 96. / 72.),
            ("pc", 16.),
            ("in", 96.),
            ("cm", 96. / 2.54),
            ("mm", 96. / 25.4),
            ("rem", 16.),
            ("em", 16.),
            ("ex", 8.),
        ];
        let (numero, unidad) = unidades
            .into_iter()
            .find_map(|(sufijo, unidad)| Some((valor.strip_suffix(sufijo)?, unidad)))
            .unwrap_or((valor, 1.));
        let medida = numero.trim_end().parse::<f32>().ok()? * unidad;
        (medida.is_finite() && medida >= 0.).then_some(medida)
    };
    let (width, height) = (medida("width"), medida("height"));
    let proporcion = |ancho: f32, alto: f32| {
        Some(ancho / alto).filter(|proporcion| proporcion.is_normal() && *proporcion > 0.)
    };
    if let (Some(ancho), Some(alto)) = (width, height) {
        return Some(VectorNaturalSize {
            width,
            height,
            ratio: proporcion(ancho, alto),
        });
    }
    let caja: Vec<f32> = raiz
        .attribute("viewBox")?
        .split(|letra: char| letra == ',' || letra.is_whitespace())
        .filter(|trozo| !trozo.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let &[_, _, ancho, alto] = caja.as_slice() else {
        return None;
    };
    let ratio = proporcion(ancho, alto)?;
    Some(VectorNaturalSize {
        width,
        height,
        ratio: (Encaje::de_la_raiz(raiz) != Encaje::Estirar).then_some(ratio),
    })
}

/// Cambio local de Oxido: hasta este tamaño, un `<svg>` de la página se dibuja en el acto.
const SVG_INMEDIATO: i32 = 160 * 160;
/// Cambio local de Oxido: y hasta este otro si sustituye a uno que ya se está viendo.
/// Prepararlo aparte dejaría un hueco: los fondos animados parpadeaban.
const SVG_INMEDIATO_SI_SUSTITUYE: i32 = 2600 * 1600;

/// Cambio local de Oxido: los `<svg>` de la propia página llegan ya como dirección `data:`
/// terminada en `#svg-…` (ver svgsvgelement.rs). Pedirlos como si vinieran de la red
/// hacía parpadear los iconos cada vez que cambiaban.
fn svg_de_la_pagina(url: &ServoUrl) -> Option<Vec<u8>> {
    if url.scheme() != "data" || !url.fragment()?.starts_with("svg-") {
        return None;
    }
    let datos = url.as_str().strip_prefix("data:image/svg+xml;base64,")?;
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(datos.split('#').next()?)
        .ok()
}

impl std::fmt::Debug for VectorImageData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VectorImageData").finish()
    }
}

enum DecodedImage {
    Raster(RasterImage),
    Vector(VectorImageData),
}

/// Message that the decoder worker threads send to the image cache.
struct DecoderMsg {
    key: LoadKey,
    image: Option<DecodedImage>,
}

#[derive(MallocSizeOf)]
enum ImageBytes {
    InProgress(Vec<u8>),
    Complete(#[conditional_malloc_size_of] Arc<Vec<u8>>),
}

impl ImageBytes {
    fn extend_from_slice(&mut self, data: &[u8]) {
        match *self {
            ImageBytes::InProgress(ref mut bytes) => bytes.extend_from_slice(data),
            ImageBytes::Complete(_) => panic!("attempted modification of complete image bytes"),
        }
    }

    fn mark_complete(&mut self) -> Arc<Vec<u8>> {
        let mut bytes = {
            let own_bytes = match *self {
                ImageBytes::InProgress(ref mut bytes) => bytes,
                ImageBytes::Complete(_) => panic!("attempted modification of complete image bytes"),
            };
            mem::take(own_bytes)
        };
        bytes.shrink_to_fit();
        let bytes = Arc::new(bytes);
        *self = ImageBytes::Complete(bytes.clone());
        bytes
    }

    fn as_slice(&self) -> &[u8] {
        match *self {
            ImageBytes::InProgress(ref bytes) => bytes,
            ImageBytes::Complete(ref bytes) => bytes,
        }
    }

    fn set_capacity(&mut self, size: usize) {
        match self {
            ImageBytes::InProgress(items) => items.reserve(size.saturating_sub(items.len())),
            ImageBytes::Complete(_) => error!("Want to set capacity on already completed image."),
        }
    }
}

// A key used to communicate during loading.
type LoadKey = PendingImageId;

#[derive(Default, MallocSizeOf)]
struct LoadKeyGenerator {
    counter: u64,
}

impl LoadKeyGenerator {
    fn new() -> LoadKeyGenerator {
        LoadKeyGenerator { counter: 0 }
    }
    fn next(&mut self) -> PendingImageId {
        self.counter += 1;
        PendingImageId(self.counter)
    }
}

#[derive(Debug)]
enum LoadResult {
    LoadedRasterImage(RasterImage),
    LoadedVectorImage(VectorImageData),
    FailedToLoadOrDecode,
}

/// Represents an image that is either being loaded
/// by the resource thread, or decoded by a worker thread.
#[derive(MallocSizeOf)]
struct PendingLoad {
    /// The bytes loaded so far. Reset to an empty vector once loading
    /// is complete and the buffer has been transmitted to the decoder.
    bytes: ImageBytes,

    /// Image metadata, if available.
    metadata: Option<ImageMetadata>,

    /// Once loading is complete, the result of the operation.
    result: Option<Result<(), NetworkError>>,

    /// The time when the response finished loading.
    response_end: Option<CrossProcessInstant>,

    /// The listeners that are waiting for this response to complete.
    listeners: Vec<ImageLoadListener>,

    /// The url being loaded. Do not forget that this may be several Mb
    /// if we are loading a data: url.
    url: ServoUrl,

    /// The origin that requested this load.
    load_origin: ImmutableOrigin,

    /// The CORS attribute setting for the requesting
    cors_setting: Option<CorsSettings>,

    /// The CORS status of this image response.
    cors_status: CorsStatus,

    /// The URL of the final response that contains a body.
    final_url: Option<ServoUrl>,

    /// The MIME type from the `Content-type` header of the HTTP response, if any.
    content_type: Option<Mime>,
}

impl PendingLoad {
    fn new(
        url: ServoUrl,
        load_origin: ImmutableOrigin,
        cors_setting: Option<CorsSettings>,
    ) -> PendingLoad {
        PendingLoad {
            bytes: ImageBytes::InProgress(vec![]),
            metadata: None,
            result: None,
            response_end: None,
            listeners: vec![],
            url,
            load_origin,
            final_url: None,
            cors_setting,
            cors_status: CorsStatus::Unsafe,
            content_type: None,
        }
    }

    fn add_listener(&mut self, listener: ImageLoadListener) {
        self.listeners.push(listener);
    }
}

#[derive(Default, MallocSizeOf)]
struct RasterizationTask {
    #[ignore_malloc_size_of = "Fn is difficult to measure"]
    listeners: Vec<(PipelineId, ImageCacheResponseCallback)>,
    result: Option<RasterImage>,
}

/// Used for storing images that do not have a `WebRenderImageKey` yet.
#[derive(Debug, MallocSizeOf)]
enum PendingKey {
    RasterImage((LoadKey, RasterImage)),
    Svg((LoadKey, RasterImage, DeviceIntSize)),
}

/// The state of the `WebRenderImageKey`` cache
#[derive(Debug, Default, MallocSizeOf)]
enum KeyCacheState {
    /// We already requested a batch of keys.
    PendingBatch,
    /// We have some keys in the cache.
    Ready(Vec<WebRenderImageKey>),
    /// Currently filling images from the KeyCache. No new keys will be requested.
    Processing,
    /// We will not process any images anymore because the pipeline is shut down.
    #[default]
    PipelineClosed,
}

impl KeyCacheState {
    fn size(&self) -> usize {
        match self {
            KeyCacheState::PendingBatch |
            KeyCacheState::Processing |
            KeyCacheState::PipelineClosed => 0,
            KeyCacheState::Ready(items) => items.len(),
        }
    }
}

/// As getting new keys takes a round trip over the constellation, we keep a small cache of them.
/// Additionally, this cache will store image resources that do not have a key yet because those
/// are needed to complete the load.
#[derive(Default, MallocSizeOf)]
struct KeyCache {
    /// A cache of `WebRenderImageKey`.
    cache: KeyCacheState,
    /// These images are loaded but have no key assigned to yet.
    images_pending_keys: VecDeque<PendingKey>,
    /// A set of `LoadKey` and image size pairs which have been evicted
    /// but are either being rasterized or are in images_pending_key
    evicted_images: HashSet<(LoadKey, DeviceIntSize)>,
}

impl KeyCache {
    fn new() -> Self {
        KeyCache {
            cache: KeyCacheState::Ready(Vec::new()),
            images_pending_keys: VecDeque::new(),
            evicted_images: HashSet::new(),
        }
    }
}

#[derive(Debug, Default, MallocSizeOf)]
/// A structure that stores if a current SVG element with a PendingImageId and a DeviceIntSize is already being rasterized.
struct SvgRasterizationTaskStore(FxHashSet<(PendingImageId, DeviceIntSize)>);

impl SvgRasterizationTaskStore {
    /// Returns true if it is already being rasterized, otherwise false and sets it.
    fn is_or_set_being_rasterized(
        &mut self,
        pending_image_id: PendingImageId,
        size: DeviceIntSize,
    ) -> bool {
        !self.0.insert((pending_image_id, size))
    }

    /// Removes the task
    fn remove_being_rasterized(&mut self, pending_image_id: PendingImageId, size: DeviceIntSize) {
        self.0.remove(&(pending_image_id, size));
    }

    fn remove_all_for_id(&mut self, pending_image_id: PendingImageId) {
        self.0.retain(|(id, _size)| *id != pending_image_id);
    }
}

/// Cambio local de Oxido: pinta un dibujo vectorial al tamaño pedido. Falla si `resvg` entra en pánico.
fn dibujar_vectorial(
    vector_image: &VectorImageData,
    tamano: tiny_skia::IntSize,
) -> std::thread::Result<RasterImage> {
    let natural_size = vector_image.svg_tree.size().to_int_size();
    let escala_x = tamano.width() as f32 / natural_size.width() as f32;
    let escala_y = tamano.height() as f32 / natural_size.height() as f32;
    let (escala_x, escala_y) = match vector_image.encaje {
        Encaje::Estirar => (escala_x, escala_y),
        Encaje::Contener => (escala_x.min(escala_y), escala_x.min(escala_y)),
        Encaje::Cubrir => (escala_x.max(escala_y), escala_x.max(escala_y)),
    };
    let transform = tiny_skia::Transform::from_row(
        escala_x,
        0.,
        0.,
        escala_y,
        (tamano.width() as f32 - natural_size.width() as f32 * escala_x) /
            2.,
        (tamano.height() as f32 -
            natural_size.height() as f32 * escala_y) /
            2.,
    );
    let mut pixmap = tiny_skia::Pixmap::new(
        tamano.width(),
        tamano.height(),
    )
    .unwrap();

    // Some SVG documents, primarily ones created by fuzzers, can cause resvg to fail
    // assertions and panic. We catch any panics in `resvg::render` here so that we don't
    // crash the whole engine for such cases. In case of a panic, the completion listeners
    // added for this request will never get called.
    //
    // We also need to set `SUPPRESS_ABORT_IN_PANIC_HOOK` for the duration of the call
    // because servoshell registers a custom hook that intercepts the panic and crashes
    // the process when run in hard_fail mode.
    //
    // `AssertUnwindSafe` should be safe here since we will remove the `vector_image`
    // from `store.vector_images` and won't use it again. This assumes `resvg::render`
    // doesn't use internal global state that could become invalid after the panic.
    SUPPRESS_ABORT_IN_PANIC_HOOK.set(true);
    let resultado = std::panic::catch_unwind(AssertUnwindSafe(|| {
        resvg::render(&vector_image.svg_tree, transform, &mut pixmap.as_mut());

        let bytes = pixmap.take();
        let frame = ImageFrame {
            delay: None,
            byte_range: 0..bytes.len(),
            width: tamano.width(),
            height: tamano.height(),
        };

        RasterImage {
            metadata: ImageMetadata {
                width: tamano.width(),
                height: tamano.height(),
            },
            format: PixelFormat::RGBA8,
            frames: vec![frame],
            bytes: Arc::new(bytes),
            id: None,
            cors_status: vector_image.cors_status,
            load_time: None,
            is_opaque: false,
            loop_count: None,
        }
    }));
    SUPPRESS_ABORT_IN_PANIC_HOOK.set(false);
    resultado
}

/// ## Image cache implementation.
#[derive(MallocSizeOf)]
struct ImageCacheStore {
    /// Images that are loading over network, or decoding.
    pending_loads: AllPendingLoads,

    /// Images that have finished loading (successful or not)
    completed_loads: HashMap<ImageKey, CompletedLoad>,

    /// Vector (e.g. SVG) images that have been sucessfully loaded and parsed
    /// but are yet to be rasterized. Since the same SVG data can be used for
    /// rasterizing at different sizes, we use this hasmap to share the data.
    vector_images: FxHashMap<PendingImageId, VectorImageData>,

    /// Vector images for which rasterization at a particular size has started
    /// or completed. If completed, the `result` member of `RasterizationTask`
    /// contains the rasterized image.
    rasterized_vector_images: FxHashMap<(PendingImageId, DeviceIntSize), RasterizationTask>,

    /// Cambio local de Oxido: dibujos vectoriales pintados para los lienzos, del más antiguo al
    /// más reciente. Un juego dibuja los mismos en cada fotograma.
    #[ignore_malloc_size_of = "acotado por MAX_DIBUJOS_DE_LIENZO"]
    dibujos_de_lienzo: VecDeque<((PendingImageId, DeviceIntSize), Arc<RasterImage>)>,

    /// Maps a pending image id to a set of sizes for which that image was requested
    svg_rasterization_task_store: SvgRasterizationTaskStore,

    /// The [`RasterImage`] used for the broken image icon, initialized lazily, only when necessary.
    #[conditional_malloc_size_of]
    broken_image_icon_image: OnceCell<Option<Arc<RasterImage>>>,

    /// Cross-process `Paint` API instance.
    paint_api: CrossProcessPaintApi,

    /// The [`WebView`] of the `Webview` associated with this [`ImageCache`].
    webview_id: WebViewId,

    /// The [`PipelineId`] of the `Pipeline` associated with this [`ImageCache`].
    pipeline_id: PipelineId,

    /// Main struct to handle the cache of `WebRenderImageKey` and
    /// images that do not have a key yet.
    key_cache: KeyCache,
}

impl ImageCacheStore {
    #[cfg(feature = "test-util")]
    fn number_of_rasterize_tasks(&self) -> usize {
        self.svg_rasterization_task_store.0.len()
    }

    /// Finishes loading the image by setting the WebRenderImageKey and calling `compete_load` or `complete_load_svg`.
    fn set_key_and_finish_load(&mut self, pending_image: PendingKey, image_key: WebRenderImageKey) {
        match pending_image {
            PendingKey::RasterImage((pending_id, mut raster_image)) => {
                // We can have concurrent sync and async loads for the same image, so if it's
                // not pending anymore we early return since the async result will be ignored in that case.
                if self.pending_loads.get_by_key_mut(&pending_id).is_none() {
                    return;
                }
                set_webrender_image_key(&self.paint_api, &mut raster_image, image_key);
                self.complete_load(pending_id, LoadResult::LoadedRasterImage(raster_image));
            },
            PendingKey::Svg((pending_id, mut raster_image, requested_size)) => {
                // We can have concurrent sync and async loads for the same image, so if it's
                // not pending anymore we early return since the async result will be ignored in that case.
                if !self
                    .rasterized_vector_images
                    .contains_key(&(pending_id, requested_size))
                {
                    return;
                }
                set_webrender_image_key(&self.paint_api, &mut raster_image, image_key);
                self.svg_rasterization_task_store
                    .remove_being_rasterized(pending_id, requested_size);
                self.complete_load_svg(raster_image, pending_id, requested_size);
            },
        }
    }

    /// If a key is available the image will be immediately loaded, otherwise it will load then the next batch of
    /// keys is received. Only call this if the image does not have a `LoadKey` yet.
    fn load_image_with_keycache(&mut self, pending_image: PendingKey) {
        if let PendingKey::Svg((pending_id, ref _raster_image, requested_size)) = pending_image &&
            self.key_cache
                .evicted_images
                .remove(&(pending_id, requested_size))
        {
            self.svg_rasterization_task_store
                .remove_being_rasterized(pending_id, requested_size);
            return;
        }
        match self.key_cache.cache {
            KeyCacheState::PendingBatch | KeyCacheState::Processing => {
                self.key_cache.images_pending_keys.push_back(pending_image);
            },
            KeyCacheState::Ready(ref mut cache) => match cache.pop() {
                Some(image_key) => {
                    self.set_key_and_finish_load(pending_image, image_key);
                },
                None => {
                    self.key_cache.images_pending_keys.push_back(pending_image);
                    self.fetch_more_image_keys();
                },
            },
            KeyCacheState::PipelineClosed => {},
        }
    }

    fn evict_image_from_keycache(
        &mut self,
        image_id: &PendingImageId,
        requested_size: &DeviceIntSize,
    ) {
        self.key_cache
            .evicted_images
            .insert((*image_id, *requested_size));
    }

    fn fetch_more_image_keys(&mut self) {
        self.key_cache.cache = KeyCacheState::PendingBatch;
        self.paint_api
            .generate_image_key_async(self.webview_id, self.pipeline_id);
    }

    /// Insert received keys into the cache and complete the loading of images.
    fn insert_keys_and_load_images(&mut self, image_keys: Vec<WebRenderImageKey>) {
        match &mut self.key_cache.cache {
            KeyCacheState::Processing => {
                // We can set this now to ready as we have the exclusive write access.
                self.key_cache.cache = KeyCacheState::Ready(image_keys);
                let len = min(
                    self.key_cache.cache.size(),
                    self.key_cache.images_pending_keys.len(),
                );
                let images = self
                    .key_cache
                    .images_pending_keys
                    .drain(0..len)
                    .collect::<Vec<PendingKey>>();
                for key in images {
                    self.load_image_with_keycache(key);
                }
                // It is important to fetch new image keys as we might have missed previous returns.
                if !self.key_cache.images_pending_keys.is_empty() {
                    self.paint_api
                        .generate_image_key_async(self.webview_id, self.pipeline_id);
                    self.key_cache.cache = KeyCacheState::PendingBatch
                }
            },
            KeyCacheState::PendingBatch | KeyCacheState::Ready(_) => {
                unreachable!("A batch was received while we didn't request one")
            },
            PipelineClosed => {},
        }
    }

    /// Complete the loading the of the rasterized svg image. This needs the `RasterImage` to
    /// already have a `WebRenderImageKey`.
    fn complete_load_svg(
        &mut self,
        rasterized_image: RasterImage,
        pending_image_id: PendingImageId,
        requested_size: DeviceIntSize,
    ) {
        let listeners = {
            self.rasterized_vector_images
                .get_mut(&(pending_image_id, requested_size))
                .map(|task| {
                    task.result = Some(rasterized_image);
                    std::mem::take(&mut task.listeners)
                })
                .unwrap_or_default()
        };

        Self::notify_rasterization_listeners(listeners, pending_image_id, requested_size);
    }

    fn notify_rasterization_listeners(
        listeners: Vec<(PipelineId, ImageCacheResponseCallback)>,
        image_id: PendingImageId,
        requested_size: DeviceIntSize,
    ) {
        for (pipeline_id, callback) in listeners {
            callback(ImageCacheResponseMessage::VectorImageRasterizationComplete(
                RasterizationCompleteResponse {
                    pipeline_id,
                    image_id,
                    requested_size,
                },
            ));
        }
    }

    /// The rest of complete load. This requires that images have a valid `WebRenderImageKey`.
    fn complete_load(&mut self, key: LoadKey, load_result: LoadResult) {
        debug!("Completed decoding for {:?}", load_result);
        let pending_load = match self.pending_loads.remove(&key) {
            Some(load) => load,
            None => return,
        };
        let url = pending_load.final_url;
        let image_response = match load_result {
            LoadResult::LoadedRasterImage(mut raster_image) => {
                assert!(raster_image.id.is_some());
                raster_image.load_time = pending_load.response_end;
                ImageResponse::Loaded(Image::Raster(Arc::new(raster_image)), url.unwrap())
            },
            LoadResult::LoadedVectorImage(vector_image) => {
                self.vector_images.insert(key, vector_image.clone());
                // Cambio local de Oxido: el tamaño que declara, no el de su `viewBox`.
                let (width, height) = vector_image.natural_size.concrete_size();
                let metadata = ImageMetadata {
                    width: width.round().max(1.) as u32,
                    height: height.round().max(1.) as u32,
                };

                let vector_image = VectorImage {
                    id: key,
                    svg_id: None,
                    metadata,
                    natural_size: vector_image.natural_size,
                    cors_status: vector_image.cors_status,
                    load_time: pending_load.response_end,
                };
                ImageResponse::Loaded(Image::Vector(vector_image), url.unwrap())
            },
            LoadResult::FailedToLoadOrDecode => ImageResponse::FailedToLoadOrDecode,
        };

        let completed_load = CompletedLoad::new(image_response.clone(), key);
        self.completed_loads.insert(
            (
                pending_load.url,
                pending_load.load_origin,
                pending_load.cors_setting,
            ),
            completed_load,
        );

        for listener in pending_load.listeners {
            listener.respond(image_response.clone());
        }
    }

    fn remove_loaded_image(
        &mut self,
        url: &ServoUrl,
        origin: &ImmutableOrigin,
        cors_setting: &Option<CorsSettings>,
    ) {
        if let Some(loaded_image) =
            self.completed_loads
                .remove(&(url.clone(), origin.clone(), *cors_setting)) &&
            let ImageResponse::Loaded(Image::Raster(image), _) = loaded_image.image_response &&
            let Some(id) = image.id
        {
            self.paint_api.update_images(
                self.webview_id.into(),
                vec![ImageUpdate::DeleteImage(id)].into(),
            );
        }
    }

    fn remove_rasterized_vector_image(
        &mut self,
        image_id: &PendingImageId,
        device_size: &DeviceIntSize,
    ) {
        if let Some(entry) = self
            .rasterized_vector_images
            .remove(&(*image_id, *device_size))
        {
            if let Some(result) = entry.result {
                if let Some(image_id) = result.id {
                    self.paint_api.update_images(
                        self.webview_id.into(),
                        vec![ImageUpdate::DeleteImage(image_id)].into(),
                    );
                }
            } else {
                // If there is no corresponding rasterized_vector_image result,
                // then the vector image is either being rasterized or is in
                // self.store.key_cache.pending_image_keys. Either way, we need to notify the
                // KeyCache that it was evicted.
                self.evict_image_from_keycache(image_id, device_size);
                // Cambio local de Oxido: quien lo esperaba no se enteraba, y la página pasaba por
                // no estar lista (al imprimir o capturar) hasta que se cerraba.
                Self::notify_rasterization_listeners(entry.listeners, *image_id, *device_size);
            }
        } else {
            // If there is no corresponding rasterized_vector_image result,
            // then the vector image is either being rasterized or is in
            // self.store.key_cache.pending_image_keys. Either way, we need to notify the
            // KeyCache that it was evicted.
            self.evict_image_from_keycache(image_id, device_size);
        }
    }

    /// Return a completed image if it exists, or None if there is no complete load
    /// or the complete load is not fully decoded or is unavailable.
    fn get_completed_image_if_available(
        &self,
        url: ServoUrl,
        origin: ImmutableOrigin,
        cors_setting: Option<CorsSettings>,
    ) -> Option<Result<(Image, ServoUrl), ()>> {
        self.completed_loads
            .get(&(url, origin, cors_setting))
            .map(|completed_load| match &completed_load.image_response {
                ImageResponse::Loaded(image, url) => Ok((image.clone(), url.clone())),
                ImageResponse::FailedToLoadOrDecode | ImageResponse::MetadataLoaded(_) => Err(()),
            })
    }

    /// Handle a message from one of the decoder worker threads or from a sync
    /// decoding operation.
    fn handle_decoder(&mut self, msg: DecoderMsg) {
        let image = match msg.image {
            None => LoadResult::FailedToLoadOrDecode,
            Some(DecodedImage::Raster(raster_image)) => {
                self.load_image_with_keycache(PendingKey::RasterImage((msg.key, raster_image)));
                return;
            },
            Some(DecodedImage::Vector(vector_image_data)) => {
                LoadResult::LoadedVectorImage(vector_image_data)
            },
        };
        self.complete_load(msg.key, image);
    }
}

pub struct ImageCacheFactoryImpl {
    /// The data to use for the broken image icon used when images cannot load.
    broken_image_icon_data: Arc<ResourceBytes>,
    /// Thread pool for image decoding
    thread_pool: Arc<ThreadPool>,
}

impl ImageCacheFactoryImpl {
    pub fn new(broken_image_icon_data: ResourceBytes) -> Self {
        debug!("Creating new ImageCacheFactoryImpl");

        Self {
            broken_image_icon_data: Arc::new(broken_image_icon_data),
            thread_pool: ThreadPool::global(),
        }
    }
}

impl ImageCacheFactory for ImageCacheFactoryImpl {
    fn create(
        &self,
        webview_id: WebViewId,
        pipeline_id: PipelineId,
        paint_api: &CrossProcessPaintApi,
        font_resolver: Arc<dyn FontResolver>,
    ) -> Arc<dyn ImageCache> {
        let image_string_href_resolver = Box::new(move |_: &str, _: &usvg::Options| {
            // Do not try to load `href` in <image> as local file path.
            None
        });
        let font_resolver2 = font_resolver.clone();
        let font_resolver3 = font_resolver.clone();
        let usvg_font_resolver = usvg::FontResolver {
            select_font: Box::new(move |font, database| font_resolver2.resolve(font, database)),
            select_fallback: Box::new(move |char, ids, database| {
                font_resolver3.resolve_fallback(char, ids, database)
            }),
        };

        let opt = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                resolve_string: image_string_href_resolver,
            },
            font_resolver: usvg_font_resolver,
            fontdb: Arc::new(fontdb::Database::new()),
            max_depth: MAX_SVG_DEPTH,
            ..usvg::Options::default()
        };

        Arc::new(ImageCacheImpl {
            store: Arc::new(Mutex::new(ImageCacheStore {
                pending_loads: AllPendingLoads::new(),
                completed_loads: HashMap::new(),
                vector_images: FxHashMap::default(),
                rasterized_vector_images: FxHashMap::default(),
                dibujos_de_lienzo: VecDeque::new(),
                broken_image_icon_image: OnceCell::new(),
                paint_api: paint_api.clone(),
                pipeline_id,
                webview_id,
                key_cache: KeyCache::new(),
                svg_rasterization_task_store: SvgRasterizationTaskStore::default(),
            })),
            svg_id_image_id_map: Arc::new(Mutex::new(FxHashMap::default())),
            broken_image_icon_data: self.broken_image_icon_data.clone(),
            thread_pool: self.thread_pool.clone(),
            usvg_options: Arc::new(opt),
            usvg_font_resolver: font_resolver.clone(),
        })
    }
}

pub struct ImageCacheImpl {
    /// Per-[`ImageCache`] data.
    store: Arc<Mutex<ImageCacheStore>>,
    /// Maps an SVGElement uuid to a pending image id in the store
    svg_id_image_id_map: Arc<Mutex<FxHashMap<Uuid, PendingImageId>>>,
    /// The data to use for the broken image icon used when images cannot load.
    broken_image_icon_data: Arc<ResourceBytes>,
    /// Thread pool for image decoding. This is shared with other [`ImageCache`]s in the
    /// same process.
    thread_pool: Arc<ThreadPool>,
    /// The options for usvg. Contains a fontdb::Database and fontresolver.
    usvg_options: Arc<usvg::Options<'static>>,
    /// A font resolve used for resolving fonts when rasterizing SVGs.
    ///
    /// This is only used inside `usvg::Options` but is here so we can measure it.
    usvg_font_resolver: Arc<dyn FontResolver>,
}

impl ImageCache for ImageCacheImpl {
    fn memory_reports(&self, prefix: &str, ops: &mut MallocSizeOfOps) -> Vec<Report> {
        let store_size = self.store.lock().size_of(ops);
        let fontdb_size = self.usvg_options.conditional_size_of(ops);
        let broken_image_size = self.broken_image_icon_data.conditional_size_of(ops);
        let svg_id_map = self.svg_id_image_id_map.conditional_size_of(ops);
        let svg_font_resolver = self.usvg_font_resolver.size_of(ops);
        vec![
            Report {
                path: path![prefix, "image-cache", "cache"],
                kind: ReportKind::ExplicitSystemHeapSize,
                size: store_size,
            },
            Report {
                path: path![prefix, "image-cache", "svg_id_map"],
                kind: ReportKind::ExplicitSystemHeapSize,
                size: svg_id_map,
            },
            Report {
                path: path![prefix, "image-cache", "broken_image_icon"],
                kind: ReportKind::ExplicitSystemHeapSize,
                size: broken_image_size,
            },
            Report {
                path: path![prefix, "image-cache", "svg_font_resolver"],
                kind: ReportKind::ExplicitSystemHeapSize,
                size: svg_font_resolver,
            },
            Report {
                path: path![prefix, "image-cache", "usvg_options"],
                kind: ReportKind::ExplicitSystemHeapSize,
                size: fontdb_size,
            },
        ]
    }

    #[cfg(feature = "test-util")]
    fn number_of_rasterize_tasks(&self) -> usize {
        self.store.lock().number_of_rasterize_tasks()
    }

    fn get_image_key(&self) -> Option<WebRenderImageKey> {
        let mut store = self.store.lock();
        if let KeyCacheState::Ready(ref mut cache) = store.key_cache.cache {
            if let Some(image_key) = cache.pop() {
                return Some(image_key);
            }

            store.fetch_more_image_keys();
        }

        store
            .paint_api
            .generate_image_key_blocking(store.webview_id)
    }

    fn get_image(
        &self,
        url: ServoUrl,
        origin: ImmutableOrigin,
        cors_setting: Option<CorsSettings>,
    ) -> Option<Image> {
        let store = self.store.lock();
        let result = store.get_completed_image_if_available(url, origin, cors_setting);
        match result {
            Some(Ok((img, _))) => Some(img),
            _ => None,
        }
    }

    fn get_cached_image_status(
        &self,
        url: ServoUrl,
        origin: &ImmutableOrigin,
        cors_setting: Option<CorsSettings>,
    ) -> ImageCacheResult {
        let mut store = self.store.lock();
        if let Some(result) =
            store.get_completed_image_if_available(url.clone(), origin.clone(), cors_setting)
        {
            match result {
                Ok((image, image_url)) => {
                    debug!("{} is available", url);
                    return ImageCacheResult::Available(ImageOrMetadataAvailable::ImageAvailable {
                        image,
                        url: image_url,
                    });
                },
                Err(()) => {
                    debug!("{} is not available", url);
                    return ImageCacheResult::FailedToLoadOrDecode;
                },
            }
        }

        let result = store
            .pending_loads
            .get_cached(url.clone(), origin, cors_setting);
        match result {
            CacheResult::Hit(key, pl) => match (&pl.result, &pl.metadata) {
                (&Some(Ok(_)), _) => ImageCacheResult::Pending(key),
                (&None, Some(meta)) => {
                    debug!("Metadata available for {} ({:?})", url, key);
                    ImageCacheResult::Available(ImageOrMetadataAvailable::MetadataAvailable(
                        *meta, key,
                    ))
                },
                (&Some(Err(_)), _) | (&None, &None) => {
                    debug!("{} ({:?}) is still pending", url, key);
                    ImageCacheResult::Pending(key)
                },
            },
            CacheResult::Miss(Some((key, pending_load)))
                if let Some(bytes) = svg_de_la_pagina(&url) =>
            {
                pending_load.final_url = Some(url.clone());
                pending_load.response_end = Some(CrossProcessInstant::now());
                drop(store);
                let image = parse_svg_document_in_memory(
                    &bytes,
                    CorsStatus::Safe,
                    self.usvg_options.clone(),
                )
                .ok()
                .map(DecodedImage::Vector);
                let mut store = self.store.lock();
                store.handle_decoder(DecoderMsg { key, image });
                match store.get_completed_image_if_available(url, origin.clone(), cors_setting) {
                    Some(Ok((image, url))) => {
                        ImageCacheResult::Available(ImageOrMetadataAvailable::ImageAvailable {
                            image,
                            url,
                        })
                    },
                    _ => ImageCacheResult::FailedToLoadOrDecode,
                }
            },
            CacheResult::Miss(Some((key, _pl))) => {
                debug!("Should be requesting {} ({:?})", url, key);
                ImageCacheResult::ReadyForRequest(key)
            },
            CacheResult::Miss(None) => {
                debug!("Couldn't find an entry for {}", url);
                ImageCacheResult::FailedToLoadOrDecode
            },
        }
    }

    fn add_rasterization_complete_listener(
        &self,
        pipeline_id: PipelineId,
        image_id: PendingImageId,
        requested_size: DeviceIntSize,
        callback: ImageCacheResponseCallback,
    ) {
        {
            let mut store = self.store.lock();
            let key = (image_id, requested_size);
            if !store.vector_images.contains_key(&image_id) {
                warn!("Unknown image requested for rasterization for key {key:?}");
                return;
            };

            let Some(task) = store.rasterized_vector_images.get_mut(&key) else {
                warn!("Image rasterization task not found in the cache for key {key:?}");
                return;
            };

            // If `result` is `None`, the task is still pending.
            if task.result.is_none() {
                task.listeners.push((pipeline_id, callback));
                return;
            }
        }

        callback(ImageCacheResponseMessage::VectorImageRasterizationComplete(
            RasterizationCompleteResponse {
                pipeline_id,
                image_id,
                requested_size,
            },
        ));
    }

    fn rasterize_vector_image(
        &self,
        image_id: PendingImageId,
        requested_size: DeviceIntSize,
        svg_id: Option<Uuid>,
    ) -> RasterizationResult {
        let mut store = self.store.lock();
        let Some(vector_image) = store.vector_images.get(&image_id).cloned() else {
            warn!("Unknown image id {image_id:?} requested for rasterization");
            return RasterizationResult::InvalidSvgParameters;
        };

        // This early return relies on the fact that the result of image rasterization cannot
        // ever be `None`. If that were the case we would need to check whether the entry
        // in the `HashMap` was `Occupied` or not.
        let entry = store
            .rasterized_vector_images
            .entry((image_id, requested_size))
            .or_default();
        if let Some(result) = entry.result.as_ref() {
            return RasterizationResult::Image(result.clone());
        }

        let mut sustituye = false;
        // Cambio local de Oxido: el dibujo nuevo se queda con la clave del que sustituye. Las
        // claves llegan por lotes: al agotarse uno, el dibujo viejo ya estaba borrado y el nuevo
        // esperaba, así que todo `<svg>` animado parpadeaba.
        let mut clave_anterior = None;
        if let Some(svg_id) = svg_id &&
            let Some(old_mapped_image_id) =
                self.svg_id_image_id_map.lock().insert(svg_id, image_id) &&
            old_mapped_image_id != image_id
        {
            sustituye = true;
            store.vector_images.remove(&old_mapped_image_id);
            // Cambio local de Oxido: se borran todos los tamaños, y también de la gráfica.
            let anteriores = store
                .rasterized_vector_images
                .keys()
                .filter(|(id, _)| *id == old_mapped_image_id)
                .cloned()
                .collect::<Vec<_>>();
            for (id, size) in anteriores {
                if clave_anterior.is_none() &&
                    let Some(clave) = store
                        .rasterized_vector_images
                        .get(&(id, size))
                        .and_then(|tarea| tarea.result.as_ref()?.id)
                {
                    clave_anterior = Some(clave);
                    store.rasterized_vector_images.remove(&(id, size));
                    continue;
                }
                store.remove_rasterized_vector_image(&id, &size);
            }
            store
                .svg_rasterization_task_store
                .remove_all_for_id(old_mapped_image_id);
        }

        let natural_size = vector_image.svg_tree.size().to_int_size();
        let natural_tinyskia_size = {
            let width = natural_size.width().min(MAX_SVG_PIXMAP_DIMENSION);
            let height = natural_size.height().min(MAX_SVG_PIXMAP_DIMENSION);
            tiny_skia::IntSize::from_wh(width, height)
        };
        let tinyskia_requested_size = {
            let width = requested_size
                .width
                .try_into()
                .unwrap_or(0)
                .min(MAX_SVG_PIXMAP_DIMENSION);
            let height = requested_size
                .height
                .try_into()
                .unwrap_or(0)
                .min(MAX_SVG_PIXMAP_DIMENSION);
            tiny_skia::IntSize::from_wh(width, height).or(natural_tinyskia_size)
        };
        // Si al final no se usa, hay que soltarla para no dejar la imagen en la gráfica.
        let soltar_clave = |store: &ImageCacheStore| {
            if let Some(clave) = clave_anterior {
                store.paint_api.update_images(
                    store.webview_id.into(),
                    vec![ImageUpdate::DeleteImage(clave)].into(),
                );
            }
        };
        let Some(tinyskia_requested_size) = tinyskia_requested_size else {
            soltar_clave(&store);
            debug!(
                "Asked for requested size {:?} which has zero size, and natural size {:?} has zero dimension. Not returning image",
                requested_size, natural_size
            );
            return RasterizationResult::InvalidSvgParameters;
        };

        if natural_tinyskia_size.is_none() {
            soltar_clave(&store);
            debug!("SVG natural size has zero dimension. Not returning image");
            return RasterizationResult::InvalidSvgParameters;
        }

        if store
            .svg_rasterization_task_store
            .is_or_set_being_rasterized(image_id, requested_size)
        {
            soltar_clave(&store);
            return RasterizationResult::PendingRasterization;
        }

        let inmediato = svg_id.is_some() &&
            requested_size
                .width
                .checked_mul(requested_size.height)
                .is_some_and(|area| {
                    area <= SVG_INMEDIATO || (sustituye && area <= SVG_INMEDIATO_SI_SUSTITUYE)
                });
        drop(store);

        let store = self.store.clone();
        let dibujar = move || {
            let resvg_result = dibujar_vectorial(&vector_image, tinyskia_requested_size);

            match resvg_result {
                Ok(mut rasterized_image) => {
                    let mut store = store.lock();
                    if let Some(clave) = clave_anterior {
                        store
                            .svg_rasterization_task_store
                            .remove_being_rasterized(image_id, requested_size);
                        // Mientras se dibujaba aparte han podido descartarlo.
                        let descartado = store
                            .key_cache
                            .evicted_images
                            .remove(&(image_id, requested_size)) ||
                            !store
                                .rasterized_vector_images
                                .contains_key(&(image_id, requested_size));
                        if descartado {
                            store.paint_api.update_images(
                                store.webview_id.into(),
                                vec![ImageUpdate::DeleteImage(clave)].into(),
                            );
                            return;
                        }
                        let (descriptor, datos, _) =
                            rasterized_image.webrender_image_descriptor_and_data_for_frame(0);
                        store.paint_api.update_images(
                            store.webview_id.into(),
                            vec![ImageUpdate::UpdateImage(
                                clave,
                                descriptor,
                                SerializableImageData::Raw(datos),
                                None,
                            )]
                            .into(),
                        );
                        rasterized_image.id = Some(clave);
                        store.complete_load_svg(rasterized_image, image_id, requested_size);
                        return;
                    }
                    store.load_image_with_keycache(PendingKey::Svg((
                        image_id,
                        rasterized_image,
                        requested_size,
                    )));
                },
                Err(_) => {
                    warn!("resvg panicked while rasterizing SVG image {image_id:?} at {requested_size:?}");
                    let mut store = store.lock();
                    if let Some(clave) = clave_anterior {
                        store.paint_api.update_images(
                            store.webview_id.into(),
                            vec![ImageUpdate::DeleteImage(clave)].into(),
                        );
                    }
                    // Clean up data for this rasterization request.
                    store
                        .svg_rasterization_task_store
                        .remove_being_rasterized(image_id, requested_size);
                    store
                        .rasterized_vector_images
                        .remove(&(image_id, requested_size));

                    // Remove the `image_id` from `vector_images` so the check at the top of this
                    // method will fail for subsequent calls and won't trigger rasterization
                    // again. Note, however, this means subsequent rasterization requests for
                    // a different `requested_size` will also fail, but the panics in resvg so far
                    // seem indepenent of the size, so this should be good enough.
                    store.vector_images.remove(&image_id);
                },
            }
        };
        if inmediato {
            dibujar();
            return self
                .store
                .lock()
                .rasterized_vector_images
                .get(&(image_id, requested_size))
                .and_then(|tarea| tarea.result.clone())
                .map_or(
                    RasterizationResult::PendingRasterization,
                    RasterizationResult::Image,
                );
        }
        self.thread_pool.spawn(dibujar);
        RasterizationResult::PendingRasterization
    }

    fn vector_image_pixels(
        &self,
        image_id: PendingImageId,
        size: DeviceIntSize,
    ) -> Option<Arc<RasterImage>> {
        let clave = (image_id, size);
        let vector_image = {
            let mut store = self.store.lock();
            if let Some(posicion) = store
                .dibujos_de_lienzo
                .iter()
                .rposition(|(otra, _)| *otra == clave)
            {
                let dibujo = store.dibujos_de_lienzo.remove(posicion)?;
                let imagen = dibujo.1.clone();
                store.dibujos_de_lienzo.push_back(dibujo);
                return Some(imagen);
            }
            store.vector_images.get(&image_id).cloned()?
        };

        let limitar = |lado: i32| u32::try_from(lado).ok().map(|l| l.min(MAX_SVG_PIXMAP_DIMENSION));
        let tamano = tiny_skia::IntSize::from_wh(limitar(size.width)?, limitar(size.height)?)?;
        let dibujo = dibujar_vectorial(&vector_image, tamano).map(Arc::new);

        let mut store = self.store.lock();
        let Ok(imagen) = dibujo else {
            warn!("resvg panicked while rasterizing SVG image {image_id:?} at {size:?}");
            store.vector_images.remove(&image_id);
            return None;
        };
        store.dibujos_de_lienzo.push_back((clave, imagen.clone()));
        let mut ocupado: usize = store
            .dibujos_de_lienzo
            .iter()
            .map(|(_, imagen)| imagen.bytes.len())
            .sum();
        while ocupado > MAX_DIBUJOS_DE_LIENZO && store.dibujos_de_lienzo.len() > 1 {
            if let Some((_, imagen)) = store.dibujos_de_lienzo.pop_front() {
                ocupado -= imagen.bytes.len();
            }
        }
        Some(imagen)
    }

    /// Add a new listener for the given pending image id. If the image is already present,
    /// the responder will still receive the expected response.
    fn add_listener(&self, listener: ImageLoadListener) {
        let mut store = self.store.lock();
        self.add_listener_with_store(&mut store, listener);
    }

    fn evict_completed_image(
        &self,
        url: &ServoUrl,
        origin: &ImmutableOrigin,
        cors_setting: &Option<CorsSettings>,
    ) {
        let mut store = self.store.lock();
        store.remove_loaded_image(url, origin, cors_setting);
    }

    fn evict_rasterized_image(&self, svg_id: &Uuid) {
        let mut store = self.store.lock();
        if let Some(mapped_image_id) = self.svg_id_image_id_map.lock().remove(svg_id) {
            store.pending_loads.remove(&mapped_image_id);
            store.vector_images.remove(&mapped_image_id);
            let images_to_remove = store
                .rasterized_vector_images
                .keys()
                .filter(|(id, _size)| *id == mapped_image_id)
                .cloned()
                .collect::<Vec<_>>();
            for (id, requested_size) in images_to_remove {
                store.remove_rasterized_vector_image(&id, &requested_size);
            }
        }
    }

    /// Inform the image cache about a response for a pending request.
    fn notify_pending_response(&self, id: PendingImageId, action: FetchResponseMsg) {
        match (action, id) {
            (FetchResponseMsg::ProcessRequestBody(..), _) |
            (FetchResponseMsg::ProcessCspViolations(..), _) => (),
            (FetchResponseMsg::ProcessResponse(_, response), _) => {
                debug!("Received {:?} for {:?}", response.as_ref().map(|_| ()), id);
                let mut store = self.store.lock();
                if let Some(pending_load) = store.pending_loads.get_by_key_mut(&id) {
                    let (cors_status, metadata): (_, Option<Metadata>) = match response {
                        Ok(fetch_metadata) => {
                            (fetch_metadata.cors_status(), Some(fetch_metadata.into()))
                        },
                        Err(_) => (CorsStatus::Unsafe, None),
                    };
                    let (final_url, content_type) = metadata.map_or((None, None), |metadata| {
                        (
                            Some(metadata.final_url),
                            metadata
                                .content_type
                                .map(|content_type| content_type.into_inner().into()),
                        )
                    });
                    pending_load.final_url = final_url;
                    pending_load.content_type = content_type;
                    pending_load.cors_status = cors_status;
                } else {
                    debug!("Pending load for id {:?} already evicted from cache", id);
                }
            },
            (FetchResponseMsg::ProcessResponseChunk(_, data), _) => {
                debug!("Got some data for {:?}", id);
                let mut store = self.store.lock();
                if let Some(pending_load) = store.pending_loads.get_by_key_mut(&id) {
                    pending_load.bytes.extend_from_slice(&data);

                    // jmr0 TODO: possibly move to another task?
                    if pending_load.metadata.is_none() {
                        let mut reader = std::io::Cursor::new(pending_load.bytes.as_slice());
                        if let Ok(info) = imsz_from_reader(&mut reader) {
                            let img_metadata = ImageMetadata {
                                width: info.width as u32,
                                height: info.height as u32,
                            };
                            for listener in &pending_load.listeners {
                                listener.respond(ImageResponse::MetadataLoaded(img_metadata));
                            }
                            pending_load.metadata = Some(img_metadata);
                        }
                    }
                } else {
                    debug!("Pending load for id {:?} already evicted from cache", id);
                }
            },
            (FetchResponseMsg::ProcessResponseEOF(_, result, timing), key) => {
                debug!("Received EOF for {:?}", key);
                match result {
                    Ok(_) => {
                        let (bytes, cors_status, content_type) = {
                            let mut store = self.store.lock();
                            if let Some(pending_load) = store.pending_loads.get_by_key_mut(&id) {
                                pending_load.result = Some(Ok(()));
                                pending_load.response_end = Some(
                                    timing.response_end.unwrap_or_else(CrossProcessInstant::now),
                                );
                                debug!("Async decoding {} ({:?})", pending_load.url, key);
                                (
                                    pending_load.bytes.mark_complete(),
                                    pending_load.cors_status,
                                    pending_load.content_type.clone(),
                                )
                            } else {
                                debug!("Pending load for id {:?} already evicted from cache", id);
                                return;
                            }
                        };

                        let local_store = self.store.clone();
                        let usvg_options = self.usvg_options.clone();
                        self.thread_pool.spawn(move || {
                            let msg = decode_bytes_sync(
                                key,
                                &bytes,
                                cors_status,
                                content_type,
                                usvg_options,
                            );
                            local_store.lock().handle_decoder(msg);
                        });
                    },
                    Err(error) => {
                        debug!("Processing error for {key:?}: {error:?}");
                        let mut store = self.store.lock();
                        store.complete_load(id, LoadResult::FailedToLoadOrDecode)
                    },
                }
            },
            (FetchResponseMsg::ProcessContentLength(_response_id, size), _key) => {
                let mut store = self.store.lock();
                if let Some(pending_load) = store.pending_loads.get_by_key_mut(&id) {
                    pending_load.bytes.set_capacity(size);
                }
            },
        }
    }

    /// This method does not block
    fn dispatch_fill_key_cache_with_batch_of_keys(&self, image_keys: Vec<WebRenderImageKey>) {
        // This is safe to do because of the following reason.
        // The only way this can be in a unwelcome state is the following chain of events
        // dispatch_fill_key -> get_image_key -> fetch_image_keys -> insert_keys_and_load_images.
        // However, we ignore all calls for this when the state is set to processing. Returning
        // the state to anything else enforces that we have the exclusive write access to the KeyCache.
        self.store.lock().key_cache.cache = KeyCacheState::Processing;

        let store = self.store.clone();
        self.thread_pool.spawn(move || {
            store.lock().insert_keys_and_load_images(image_keys);
        });
    }

    fn clear(&self) {
        self.store.lock().clear();
        *self.svg_id_image_id_map.lock() = Default::default();
    }

    fn get_broken_image_icon(&self) -> Option<Arc<RasterImage>> {
        let store = self.store.lock();
        store
            .broken_image_icon_image
            .get_or_init(|| {
                let mut image = load_from_memory(
                    self.broken_image_icon_data.as_ref().as_ref(),
                    CorsStatus::Unsafe,
                )
                .or_else(|| load_from_memory(FALLBACK_RIPPY, CorsStatus::Unsafe))?;
                let image_key = store
                    .paint_api
                    .generate_image_key_blocking(store.webview_id)
                    .expect("Could not generate image key for broken image icon");
                set_webrender_image_key(&store.paint_api, &mut image, image_key);
                Some(Arc::new(image))
            })
            .clone()
    }
}

impl ImageCacheStore {
    /// Clear the image cache.
    // Webrender currently does not care about keys that are loaded but do not have an image attached to it.
    fn clear(&mut self) {
        let deletions: smallvec::SmallVec<_> = self
            .completed_loads
            .values()
            .filter_map(|load| match &load.image_response {
                ImageResponse::Loaded(Image::Raster(image), _) => {
                    image.id.map(ImageUpdate::DeleteImage)
                },
                _ => None,
            })
            .chain(
                self.rasterized_vector_images
                    .values()
                    .filter_map(|task| task.result.as_ref()?.id.map(ImageUpdate::DeleteImage)),
            )
            .chain(
                self.broken_image_icon_image
                    .get()
                    .and_then(|icon| icon.as_ref())
                    .and_then(|icon| icon.id)
                    .map(ImageUpdate::DeleteImage),
            )
            .collect();
        if !deletions.is_empty() {
            self.paint_api
                .update_images(self.webview_id.into(), deletions);
        }
        // Clear these fields, since `clear()` will be called multiple times,
        // explicitly on pipeline close, and again on Drop (as a safeguard,
        // since we could forget to explicitly clear).
        self.completed_loads = Default::default();
        self.vector_images = Default::default();
        self.rasterized_vector_images = Default::default();
        self.svg_rasterization_task_store = Default::default();
        self.pending_loads = Default::default();
        self.key_cache = Default::default();

        let _ = self.broken_image_icon_image.take();
    }
}

impl Drop for ImageCacheStore {
    fn drop(&mut self) {
        self.clear();
    }
}

impl ImageCacheImpl {
    /// Require self.store.lock() before calling.
    fn add_listener_with_store(&self, store: &mut ImageCacheStore, listener: ImageLoadListener) {
        let id = listener.id;
        if let Some(load) = store.pending_loads.get_by_key_mut(&id) {
            if let Some(ref metadata) = load.metadata {
                listener.respond(ImageResponse::MetadataLoaded(*metadata));
            }
            load.add_listener(listener);
            return;
        }
        if let Some(load) = store.completed_loads.values().find(|l| l.id == id) {
            listener.respond(load.image_response.clone());
            return;
        }
        warn!("Couldn't find cached entry for listener {:?}", id);
    }
}
