/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: descargas. Una navegación cuya respuesta no se puede enseñar, o un enlace
//! con `download`, no llega a la página: la red entrega la respuesta a quien integra el motor. Así
//! se aprovecha la misma petición (cookies, formularios, direcciones de un solo uso, `blob:`) y la
//! descarga sigue aunque se cierre la pestaña.
//! <https://html.spec.whatwg.org/multipage/#downloading-hyperlinks>

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use bytes::Bytes;
use content_security_policy as csp;
use embedder_traits::GenericEmbedderProxy;
use http::header::{CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderMap, HeaderName};
use mime::Mime;
use net_traits::http_status::HttpStatus;
use net_traits::mime_classifier::MimeClassifier;
use net_traits::request::{DownloadPolicy, Request};
use net_traits::response::Response;
use net_traits::{FetchTaskTarget, ResourceFetchTiming};
use servo_url::ServoUrl;
use tokio::sync::Notify;

use crate::embedder::NetToEmbedderMsg;
use crate::fetch::methods::CancellationListener;

/// Lo que puede quedar en memoria sin guardar antes de dejar de leer de la red.
const MAX_PENDING_BYTES: usize = 16 * 1024 * 1024;

/// Archivos que muchos servidores envían como texto o sin decir qué son.
const BINARY_EXTENSIONS: &[&str] = &[
    "7z", "apk", "bin", "bz2", "deb", "dmg", "exe", "gz", "img", "iso", "jar", "msi", "rar", "rpm",
    "tar", "tgz", "xz", "zip", "zst",
];

pub enum DownloadEvent {
    Chunk(Bytes),
    Done,
    Error(String),
}

/// Lo que comparten la red y quien guarda el archivo.
#[derive(Default)]
pub(crate) struct DownloadControl {
    cancelled: AtomicBool,
    pending: AtomicUsize,
    consumed: Notify,
}

impl DownloadControl {
    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.consumed.notify_one();
    }

    /// Espera a que se haya guardado parte de lo recibido, para no acumularlo en memoria.
    pub(crate) async fn wait_for_room(&self) {
        while !self.cancelled() && self.pending.load(Ordering::Acquire) > MAX_PENDING_BYTES {
            self.consumed.notified().await;
        }
    }
}

/// Una descarga ya empezada. Si se suelta sin terminar, se cancela.
pub struct Download {
    pub url: ServoUrl,
    pub content_disposition: Option<Vec<u8>>,
    /// El nombre que propone el enlace con `download`.
    pub suggested_name: Option<String>,
    /// Tipo del archivo, sin parámetros.
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    /// La provocó un clic, una tecla o la barra de direcciones.
    pub requested_by_user: bool,
    events: Receiver<DownloadEvent>,
    control: Arc<DownloadControl>,
}

impl Download {
    /// Espera a lo siguiente que llegue. No se debe llamar desde el hilo de la interfaz.
    pub fn next_event(&self) -> DownloadEvent {
        let event = self
            .events
            .recv()
            .unwrap_or_else(|_| DownloadEvent::Error("la descarga se ha interrumpido".into()));
        if let DownloadEvent::Chunk(ref chunk) = event {
            self.control.pending.fetch_sub(chunk.len(), Ordering::AcqRel);
            self.control.consumed.notify_one();
        }
        event
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

/// ¿Esta respuesta es una descarga, y no algo que la página pueda recibir?
pub(crate) fn is_download(request: &Request, status: &HttpStatus, headers: &HeaderMap) -> bool {
    // Un error del servidor no es el archivo pedido, y una redirección aún no ha llegado a él.
    if !status.is_success() || status.in_range(204..=205) {
        return false;
    }
    match request.download {
        DownloadPolicy::Never => false,
        DownloadPolicy::Always { .. } => true,
        DownloadPolicy::IfNotDisplayable { .. } | DownloadPolicy::Forbidden => {
            let url = request.current_url();
            matches!(url.scheme(), "http" | "https" | "blob" | "data") &&
                (is_attachment(headers) || !is_displayable(&url, headers))
        },
    }
}

/// <https://www.rfc-editor.org/rfc/rfc6266#section-4.2>
fn is_attachment(headers: &HeaderMap) -> bool {
    headers.get(CONTENT_DISPOSITION).is_some_and(|value| {
        let kind = value.as_bytes().split(|byte| *byte == b';').next();
        let kind = kind.unwrap_or_default().trim_ascii();
        // Todo tipo desconocido cuenta como adjunto; un nombre suelto, no.
        !kind.is_empty() && !kind.contains(&b'=') && !kind.eq_ignore_ascii_case(b"inline")
    })
}

fn is_displayable(url: &ServoUrl, headers: &HeaderMap) -> bool {
    let content_type = content_type(headers);
    let unreliable = content_type.as_ref().is_none_or(|mime| {
        mime.essence_str() == "text/plain" ||
            matches!(
                mime.essence_str(),
                "unknown/unknown" | "application/unknown" | "*/*"
            )
    });
    if unreliable {
        // El motor mirará el contenido, pero solo sabe enseñar texto.
        return !Path::new(url.path())
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                BINARY_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
            });
    }
    content_type.is_some_and(|mime| {
        mime.type_() == mime::MULTIPART || MimeClassifier::get_media_type(&mime).is_some()
    })
}

fn content_type(headers: &HeaderMap) -> Option<Mime> {
    headers.get(CONTENT_TYPE)?.to_str().ok()?.parse().ok()
}

/// Se pone entre la red y quien pidió la respuesta, y la desvía si es una descarga.
pub(crate) struct DownloadTarget<Target> {
    inner: Target,
    embedder_proxy: GenericEmbedderProxy<NetToEmbedderMsg>,
    cancellation_listener: Arc<CancellationListener>,
    diverted: bool,
    download: Option<(Sender<DownloadEvent>, Arc<DownloadControl>)>,
}

impl<Target: FetchTaskTarget> DownloadTarget<Target> {
    pub(crate) fn new(
        inner: Target,
        embedder_proxy: GenericEmbedderProxy<NetToEmbedderMsg>,
        cancellation_listener: Arc<CancellationListener>,
    ) -> Self {
        Self {
            inner,
            embedder_proxy,
            cancellation_listener,
            diverted: false,
            download: None,
        }
    }

    fn send_to_embedder(&mut self, request: &Request, headers: &HeaderMap) {
        let (sender, events) = channel();
        let control = Arc::new(DownloadControl::default());
        // Desde aquí solo la cancela quien la recibe, no la página que la pidió.
        self.cancellation_listener.detach(control.clone());
        let bytes = |name: HeaderName| headers.get(name).map(|value| value.as_bytes().to_vec());
        let (suggested_name, requested_by_user) = match &request.download {
            DownloadPolicy::Always {
                suggested_name,
                requested_by_user,
            } => (Some(suggested_name.clone()), *requested_by_user),
            DownloadPolicy::IfNotDisplayable { requested_by_user } => (None, *requested_by_user),
            DownloadPolicy::Never | DownloadPolicy::Forbidden => (None, false),
        };
        let download = Download {
            url: request.current_url(),
            content_disposition: bytes(CONTENT_DISPOSITION),
            suggested_name: suggested_name.filter(|name| !name.is_empty()),
            content_type: content_type(headers).map(|mime| mime.essence_str().to_owned()),
            // Con el cuerpo comprimido, es el tamaño de lo que viaja y no el del archivo.
            content_length: bytes(CONTENT_LENGTH)
                .filter(|_| !headers.contains_key(CONTENT_ENCODING))
                .and_then(|value| String::from_utf8(value).ok()?.trim().parse().ok()),
            requested_by_user,
            events,
            control: control.clone(),
        };
        self.embedder_proxy
            .send(NetToEmbedderMsg::Download(request.target_webview_id, download));
        self.download = Some((sender, control));
    }

    fn send(&self, event: DownloadEvent) {
        if let Some((sender, control)) = &self.download {
            if let DownloadEvent::Chunk(ref chunk) = event {
                control.pending.fetch_add(chunk.len(), Ordering::AcqRel);
            }
            if sender.send(event).is_err() {
                control.cancel();
            }
        }
    }
}

impl<Target: FetchTaskTarget> FetchTaskTarget for DownloadTarget<Target> {
    fn process_request_body(&mut self, request: &Request) {
        self.inner.process_request_body(request);
    }

    fn process_response(&mut self, request: &Request, response: &Response) {
        let actual = response.actual_response();
        let always = matches!(request.download, DownloadPolicy::Always { .. });
        if !always && !is_download(request, &actual.status, &actual.headers) {
            return self.inner.process_response(request, response);
        }

        self.diverted = true;
        // Para la página es una respuesta sin contenido: se queda donde estaba.
        let mut empty = Response::new(
            request.current_url(),
            ResourceFetchTiming::new(request.timing_type()),
        );
        empty.status = HttpStatus::new_raw(204, b"No Content".to_vec());
        self.inner.process_response(request, &empty);
        self.inner.process_response_eof(request, &empty);

        if request.download == DownloadPolicy::Forbidden {
            return self.cancellation_listener.cancel();
        }
        self.send_to_embedder(request, &actual.headers);
        if let Some(error) = response.get_network_error() {
            self.send(DownloadEvent::Error(format!("{error:?}")));
        } else if !actual.status.is_success() {
            let status = actual.status.raw_code();
            self.send(DownloadEvent::Error(format!("el servidor responde {status}")));
        } else {
            return;
        }
        self.download = None;
    }

    fn process_response_chunk(&mut self, request: &Request, chunk: Bytes) {
        if self.diverted {
            self.send(DownloadEvent::Chunk(chunk));
        } else {
            self.inner.process_response_chunk(request, chunk);
        }
    }

    fn process_response_eof(&mut self, request: &Request, response: &Response) {
        if !self.diverted {
            return self.inner.process_response_eof(request, response);
        }
        self.send(match response.get_network_error() {
            Some(error) => DownloadEvent::Error(format!("{error:?}")),
            None if response.actual_response().aborted.load(Ordering::Acquire) => {
                DownloadEvent::Error("la descarga se ha interrumpido".into())
            },
            None => DownloadEvent::Done,
        });
        self.download = None;
    }

    fn process_csp_violations(&mut self, request: &Request, violations: Vec<csp::Violation>) {
        self.inner.process_csp_violations(request, violations);
    }

    fn process_response_length_hint(&mut self, request: &Request, length: usize) {
        if !self.diverted {
            self.inner.process_response_length_hint(request, length);
        }
    }
}

#[cfg(test)]
mod tests {
    use net_traits::blob_url_store::UrlWithBlobClaim;
    use net_traits::request::{Referrer, RequestBuilder};

    use super::*;

    fn navigation(url: &str, status: u16, headers: &[(HeaderName, &str)]) -> bool {
        let url = ServoUrl::parse(url).unwrap();
        let url = UrlWithBlobClaim::from_url_without_having_claimed_blob(url);
        let mut request = RequestBuilder::new(None, url, Referrer::NoReferrer).build();
        request.download = DownloadPolicy::IfNotDisplayable {
            requested_by_user: true,
        };
        let headers = headers
            .iter()
            .map(|(name, value)| (name.clone(), value.parse().unwrap()))
            .collect();
        is_download(&request, &HttpStatus::new_raw(status, vec![]), &headers)
    }

    #[test]
    fn attachments_are_downloads() {
        let page = "https://a.example/informe";
        let html = (CONTENT_TYPE, "text/html");
        for value in ["attachment", "ATTACHMENT; filename=\"a.html\"", "raro"] {
            assert!(navigation(page, 200, &[html.clone(), (CONTENT_DISPOSITION, value)]));
        }
        for value in ["inline", "Inline; filename=a.html", "filename=a.html", ""] {
            assert!(!navigation(page, 200, &[html.clone(), (CONTENT_DISPOSITION, value)]));
        }
    }

    #[test]
    fn only_the_final_file_is_a_download() {
        let attachment = [(CONTENT_DISPOSITION, "attachment")];
        for status in [204, 302, 404, 500] {
            assert!(!navigation("https://a.example/", status, &attachment));
        }
    }

    #[test]
    fn what_cannot_be_displayed_is_a_download() {
        let is = |url: &str, kind: &str| navigation(url, 200, &[(CONTENT_TYPE, kind)]);
        assert!(is("https://a.example/a", "application/pdf"));
        assert!(is("https://a.example/a", "application/octet-stream"));
        assert!(is("blob:https://a.example/1", "application/zip"));
        assert!(is("https://a.example/a.zip", "text/plain"));
        assert!(navigation("https://a.example/a.ZIP", 200, &[]));
        // Una página puede tener una dirección que parece un archivo.
        assert!(!is("https://a.example/a.zip", "text/html; charset=utf-8"));
        assert!(!is("https://a.example/a.txt", "text/plain"));
        assert!(!is("https://a.example/a", "image/png"));
        assert!(!is("https://a.example/a", "application/json"));
        assert!(!is("https://a.example/a", "multipart/x-mixed-replace; boundary=x"));
        assert!(!navigation("https://a.example/a", 200, &[]));
        assert!(!is("file:///C:/a.zip", "application/zip"));
    }
}
