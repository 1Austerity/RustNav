/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: `match` y `keys`, y cada pregunta al almacén va con su promesa.

use std::cell::RefCell;

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::reflector::{Reflector, reflect_dom_object};
use script_bindings::root::DomRoot;
use servo_base::generic_channel::{GenericCallback, GenericSend};
use storage_traits::cache_storage::{
    CacheFailure, CacheStorageThreadMessage, CacheStorageThreadResponse,
};
use storage_traits::client_storage::{StorageIdentifier, StorageProxyMap, StorageType};

use crate::dom::bindings::codegen::Bindings::CacheStorageBinding::{
    CacheStorageMethods, MultiCacheQueryOptions,
};
use crate::dom::bindings::codegen::UnionTypes::RequestOrUSVString;
use crate::dom::bindings::error::{Error, Fallible};
use crate::dom::bindings::refcounted::TrustedPromise;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::str::DOMString;
use crate::dom::globalscope::GlobalScope;
use crate::dom::serviceworker::cache::{Cache, cached_request, query_options};
use crate::dom::{Promise, RootedPromise};

/// <https://w3c.github.io/ServiceWorker/#cachestorage>
#[dom_struct]
pub(crate) struct CacheStorage {
    reflector_: Reflector,

    /// <https://w3c.github.io/ServiceWorker/#relevant-name-to-cache-map>
    #[no_trace]
    proxy: RefCell<Option<StorageProxyMap>>,
}

impl CacheStorage {
    fn new_inherited() -> CacheStorage {
        CacheStorage {
            reflector_: Reflector::new(),
            proxy: Default::default(),
        }
    }

    pub(crate) fn new(cx: &mut JSContext, global: &GlobalScope) -> DomRoot<CacheStorage> {
        reflect_dom_object(cx, Box::new(CacheStorage::new_inherited()), global)
    }

    /// <https://w3c.github.io/ServiceWorker/#relevant-name-to-cache-map>
    ///
    /// The relevant name to cache map for a CacheStorage object is the name to cache map associated
    /// with the result of running obtain a local storage bottle map with the object’s relevant
    /// settings object and "caches".
    fn relevant_name_to_cache_map(&self) -> Fallible<StorageProxyMap> {
        if let Some(proxy) = self.proxy.borrow().as_ref() {
            return Ok(proxy.clone());
        }
        let global = self.global();
        let origin = global.origin().immutable().clone();
        // Un origen opaco no guarda nada: todos compartirían el mismo sitio.
        if !origin.is_tuple() {
            return Err(Error::Security(Some(
                "An opaque origin has no storage.".to_owned(),
            )));
        }
        let proxy = global
            .storage_threads()
            .client_storage_handle()
            .obtain_a_storage_bottle_map(
                StorageType::Local,
                global.webview_id(),
                StorageIdentifier::Caches,
                origin,
            )
            .recv();
        let Ok(Ok(proxy)) = proxy else {
            return Err(Error::Operation(Some(
                "Could not obtain a local storage bottle map.".to_owned(),
            )));
        };
        *self.proxy.borrow_mut() = Some(proxy.clone());
        Ok(proxy)
    }

    /// Una promesa que se cumple con lo que hagan `steps` con la respuesta del almacén.
    fn ask(
        &self,
        cx: &mut JSContext,
        message: impl FnOnce(
            StorageProxyMap,
            GenericCallback<CacheStorageThreadResponse>,
        ) -> CacheStorageThreadMessage,
        steps: impl FnOnce(&mut JSContext, &RootedPromise, CacheStorageThreadResponse) -> Fallible<()>
        + Send
        + 'static,
    ) -> RootedPromise {
        let promise = Promise::new(cx, &self.global());
        match self.relevant_name_to_cache_map() {
            Ok(proxy) => {
                ask_cache_storage(cx, &promise, |callback| message(proxy, callback), steps)
            },
            Err(error) => promise.reject_error(cx, error),
        }
        promise
    }
}

/// Manda un mensaje al almacén. Su respuesta llega en una tarea de la página, donde `steps` cumple
/// la promesa, o devuelve el error con el que hay que rechazarla.
pub(crate) fn ask_cache_storage(
    cx: &mut JSContext,
    promise: &RootedPromise,
    message: impl FnOnce(GenericCallback<CacheStorageThreadResponse>) -> CacheStorageThreadMessage,
    steps: impl FnOnce(&mut JSContext, &RootedPromise, CacheStorageThreadResponse) -> Fallible<()>
    + Send
    + 'static,
) {
    let global = promise.global();
    let task_source = global
        .task_manager()
        .dom_manipulation_task_source()
        .to_sendable();
    let mut pending = Some((TrustedPromise::new(promise), steps));
    let callback = GenericCallback::new(move |response| {
        let Some((promise, steps)) = pending.take() else {
            return;
        };
        task_source.queue(task!(answer_from_cache_storage: move |cx| {
            let promise = promise.root(cx);
            let done = match response {
                Ok(response) => steps(cx, &promise, response),
                Err(error) => Err(Error::Operation(Some(format!("{error:?}")))),
            };
            if let Err(error) = done {
                promise.reject_error(cx, error);
            }
        }));
    })
    .expect("Could not create CacheStorage callback");
    if global.storage_threads().send(message(callback)).is_err() {
        promise.reject_error(
            cx,
            Error::Operation(Some("Could not run the parallel steps.".to_owned())),
        );
    }
}

/// El error de la página para uno del almacén.
pub(crate) fn cache_error(failure: CacheFailure) -> Error {
    match failure {
        CacheFailure::Duplicated => Error::InvalidState(Some(
            "Two of the requests are the same one.".to_owned(),
        )),
        CacheFailure::Full => Error::QuotaExceeded {
            quota: None,
            requested: None,
        },
        CacheFailure::Internal(error) => {
            warn!("CacheStorage: {error}");
            Error::Operation(Some("The storage has failed.".to_owned()))
        },
    }
}

/// La respuesta era de otra pregunta, y eso no puede pasar.
pub(crate) fn unexpected_answer() -> Error {
    debug_assert!(false, "Unexpected CacheStorage response.");
    Error::Operation(None)
}

fn resolve_with_found(
    cx: &mut JSContext,
    promise: &RootedPromise,
    response: CacheStorageThreadResponse,
) -> Fallible<()> {
    let CacheStorageThreadResponse::Found(found) = response else {
        return Err(unexpected_answer());
    };
    promise.resolve_native(cx, &found.map_err(cache_error)?);
    Ok(())
}

impl CacheStorageMethods<crate::DomTypeHolder> for CacheStorage {
    /// <https://w3c.github.io/ServiceWorker/#cache-storage-match>
    fn Match(
        &self,
        cx: &mut JSContext,
        request: RequestOrUSVString,
        options: &MultiCacheQueryOptions,
    ) -> RootedPromise {
        let request = match cached_request(cx, &self.global(), request) {
            Ok(request) => request,
            Err(error) => {
                let promise = Promise::new(cx, &self.global());
                promise.reject_error(cx, error);
                return promise;
            },
        };
        let cache_name = options.cacheName.as_ref().map(|name| name.to_string());
        let options = query_options(&options.parent);
        self.ask(
            cx,
            |proxy, callback| CacheStorageThreadMessage::Match {
                cache_name,
                request: Some(request),
                options,
                only_first: true,
                callback,
                proxy,
            },
            Cache::resolve_with_first_match,
        )
    }

    /// <https://w3c.github.io/ServiceWorker/#cache-storage-has>
    fn Has(&self, cx: &mut JSContext, cache_name: DOMString) -> RootedPromise {
        let cache_name = cache_name.to_string();
        self.ask(
            cx,
            |proxy, callback| CacheStorageThreadMessage::HasCache {
                cache_name,
                callback,
                proxy,
            },
            resolve_with_found,
        )
    }

    /// <https://w3c.github.io/ServiceWorker/#dom-cachestorage-open>
    fn Open(&self, cx: &mut JSContext, cache_name: DOMString) -> RootedPromise {
        let cache_name = cache_name.to_string();
        let name = cache_name.clone();
        let map = self.relevant_name_to_cache_map().ok();
        self.ask(
            cx,
            |proxy, callback| CacheStorageThreadMessage::OpenCache {
                cache_name,
                callback,
                proxy,
            },
            move |cx, promise, response| {
                let (CacheStorageThreadResponse::Done(done), Some(map)) = (response, map) else {
                    return Err(unexpected_answer());
                };
                done.map_err(cache_error)?;
                // Resolve promise with a new Cache object that represents value.
                let cache = Cache::new(cx, &promise.global(), name, map);
                promise.resolve_native(cx, &cache);
                Ok(())
            },
        )
    }

    /// <https://w3c.github.io/ServiceWorker/#dom-cachestorage-delete>
    fn Delete(&self, cx: &mut JSContext, cache_name: DOMString) -> RootedPromise {
        let cache_name = cache_name.to_string();
        self.ask(
            cx,
            |proxy, callback| CacheStorageThreadMessage::DeleteCache {
                cache_name,
                callback,
                proxy,
            },
            resolve_with_found,
        )
    }

    /// <https://w3c.github.io/ServiceWorker/#dom-cachestorage-keys>
    fn Keys(&self, cx: &mut JSContext) -> RootedPromise {
        self.ask(
            cx,
            |proxy, callback| CacheStorageThreadMessage::CacheNames { callback, proxy },
            |cx, promise, response| {
                let CacheStorageThreadResponse::CacheNames(names) = response else {
                    return Err(unexpected_answer());
                };
                let names: Vec<DOMString> = names
                    .map_err(cache_error)?
                    .into_iter()
                    .map(DOMString::from)
                    .collect();
                promise.resolve_native(cx, &names);
                Ok(())
            },
        )
    }
}
