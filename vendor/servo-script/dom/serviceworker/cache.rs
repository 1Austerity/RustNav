/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: el original solo tenía `keys`, y siempre vacío.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dom_struct::dom_struct;
use js::context::JSContext;
use js::realm::CurrentRealm;
use js::rust::HandleValue;
use net_traits::request::Request as NetTraitsRequest;
use script_bindings::reflector::{Reflector, reflect_dom_object};
use script_bindings::root::DomRoot;
use storage_traits::cache_storage::{
    CacheQueryOptions as QueryOptions, CacheStorageThreadMessage, CacheStorageThreadResponse,
    CachedRequest, CachedResponse,
};
use storage_traits::client_storage::StorageProxyMap;

use crate::dom::bindings::codegen::Bindings::CacheBinding::{CacheMethods, CacheQueryOptions};
use crate::dom::bindings::codegen::Bindings::RequestBinding::{RequestInit, RequestMethods};
use crate::dom::bindings::codegen::UnionTypes::RequestOrUSVString;
use crate::dom::bindings::conversions::root_from_handlevalue;
use crate::dom::bindings::error::{Error, ErrorResult, Fallible};
use crate::dom::bindings::refcounted::Trusted;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::fetch::request::Request;
use crate::dom::fetch::response::Response;
use crate::dom::globalscope::GlobalScope;
use crate::dom::promise::promisenativehandler::{Callback, PromiseNativeHandler};
use crate::dom::serviceworker::cachestorage::{ask_cache_storage, cache_error, unexpected_answer};
use crate::dom::{Promise, RootedPromise};
use crate::fetch::body::BodyMixin;
use crate::fetch::fetch::Fetch;
use crate::realms::enter_auto_realm;

/// <https://w3c.github.io/ServiceWorker/#cache>
#[dom_struct]
pub(crate) struct Cache {
    reflector_: Reflector,

    /// The name used to identify
    /// <https://w3c.github.io/ServiceWorker/#dfn-relevant-request-response-list>
    name: String,

    #[no_trace]
    proxy: StorageProxyMap,
}

/// Una pareja que se va a guardar.
type Entry = (CachedRequest, CachedResponse);

impl Cache {
    pub(crate) fn new(
        cx: &mut JSContext,
        global: &GlobalScope,
        name: String,
        proxy: StorageProxyMap,
    ) -> DomRoot<Cache> {
        let cache = Cache {
            reflector_: Reflector::new(),
            name,
            proxy,
        };
        reflect_dom_object(cx, Box::new(cache), global)
    }

    /// Una promesa para `request`, si se puede hacer algo con ella.
    fn with_request(
        &self,
        cx: &mut JSContext,
        request: Option<RequestOrUSVString>,
        steps: impl FnOnce(&mut JSContext, &RootedPromise, Option<CachedRequest>),
    ) -> RootedPromise {
        let global = self.global();
        let promise = Promise::new(cx, &global);
        match request
            .map(|request| cached_request(cx, &global, request))
            .transpose()
        {
            Ok(request) => steps(cx, &promise, request),
            Err(error) => promise.reject_error(cx, error),
        }
        promise
    }

    /// <https://w3c.github.io/ServiceWorker/#cache-matchall>
    fn find(
        &self,
        cx: &mut JSContext,
        request: Option<RequestOrUSVString>,
        options: &CacheQueryOptions,
        only_first: bool,
        steps: fn(&mut JSContext, &RootedPromise, CacheStorageThreadResponse) -> Fallible<()>,
    ) -> RootedPromise {
        self.with_request(cx, request, |cx, promise, request| {
            let message = |callback| CacheStorageThreadMessage::Match {
                cache_name: Some(self.name.clone()),
                request,
                options: query_options(options),
                only_first,
                callback,
                proxy: self.proxy.clone(),
            };
            ask_cache_storage(cx, promise, message, steps);
        })
    }

    /// Para `match`, de una caché o de todas.
    pub(crate) fn resolve_with_first_match(
        cx: &mut JSContext,
        promise: &RootedPromise,
        response: CacheStorageThreadResponse,
    ) -> Fallible<()> {
        let CacheStorageThreadResponse::Matches(found) = response else {
            return Err(unexpected_answer());
        };
        match found.map_err(cache_error)?.into_iter().next() {
            Some(response) => {
                let response = Response::from_cache(cx, &promise.global(), response)?;
                promise.resolve_native(cx, &response);
            },
            None => promise.resolve_native(cx, &()),
        }
        Ok(())
    }

    fn resolve_with_all_matches(
        cx: &mut JSContext,
        promise: &RootedPromise,
        response: CacheStorageThreadResponse,
    ) -> Fallible<()> {
        let CacheStorageThreadResponse::Matches(found) = response else {
            return Err(unexpected_answer());
        };
        let global = promise.global();
        let mut responses = Vec::new();
        for response in found.map_err(cache_error)? {
            responses.push(Response::from_cache(cx, &global, response)?);
        }
        promise.resolve_native(cx, &responses);
        Ok(())
    }

    /// <https://w3c.github.io/ServiceWorker/#batch-cache-operations-algorithm>
    fn store(&self, cx: &mut JSContext, promise: &RootedPromise, entries: Vec<Entry>) {
        let message = |callback| CacheStorageThreadMessage::Put {
            cache_name: self.name.clone(),
            origin: self.global().origin().immutable().clone(),
            entries,
            callback,
            proxy: self.proxy.clone(),
        };
        ask_cache_storage(cx, promise, message, |cx, promise, response| {
            let CacheStorageThreadResponse::Done(done) = response else {
                return Err(unexpected_answer());
            };
            done.map_err(cache_error)?;
            promise.resolve_native(cx, &());
            Ok(())
        });
    }
}

/// Lo que hace falta para buscar o guardar una petición, tras convertirla en un `Request`.
pub(crate) fn cached_request(
    cx: &mut JSContext,
    global: &GlobalScope,
    request: RequestOrUSVString,
) -> Fallible<CachedRequest> {
    let request = as_request(cx, global, request)?;
    let headers = request.Headers(cx).get_headers_list();
    let request: &NetTraitsRequest = &request.request();
    Ok(CachedRequest {
        url: request.url(),
        method: request.method.to_string(),
        headers: headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.as_bytes().to_vec()))
            .collect(),
    })
}

fn as_request(
    cx: &mut JSContext,
    global: &GlobalScope,
    request: RequestOrUSVString,
) -> Fallible<DomRoot<Request>> {
    match request {
        RequestOrUSVString::Request(request) => Ok(request),
        address => Request::constructor(cx, global, None, address, &RequestInit::empty(), None),
    }
}

pub(crate) fn query_options(options: &CacheQueryOptions) -> QueryOptions {
    QueryOptions {
        ignore_search: options.ignoreSearch,
        ignore_method: options.ignoreMethod,
        ignore_vary: options.ignoreVary,
    }
}

/// If innerRequest’s url’s scheme is not one of "http" and "https", or innerRequest’s method is
/// not `GET`, return a promise rejected with a TypeError.
fn check_request(request: &CachedRequest) -> ErrorResult {
    if !matches!(request.url.scheme(), "http" | "https") {
        return Err(Error::Type(c"Only http and https can be cached".to_owned()));
    }
    if request.method != "GET" {
        return Err(Error::Type(c"Only GET requests can be cached".to_owned()));
    }
    Ok(())
}

/// Las comprobaciones de <https://w3c.github.io/ServiceWorker/#cache-put> sobre la respuesta.
fn check_response(response: &CachedResponse) -> ErrorResult {
    if response.status == 206 {
        return Err(Error::Type(c"A partial response cannot be cached".to_owned()));
    }
    let is_unmatchable = response.headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("vary") &&
            value
                .split(|byte| *byte == b',')
                .any(|field| field.trim_ascii() == b"*")
    });
    if is_unmatchable {
        return Err(Error::Type(c"A response with Vary: * cannot be cached".to_owned()));
    }
    Ok(())
}

/// Lee el cuerpo entero de `response` y llama a `success` con él.
fn read_body(
    cx: &mut JSContext,
    response: &Response,
    promise: &RootedPromise,
    success: impl Fn(&mut JSContext, Option<Vec<u8>>) + 'static,
) {
    if response.is_unusable() {
        let error = c"The body of the response has already been used".to_owned();
        return promise.reject_error(cx, Error::Type(error));
    }
    let Some(stream) = response.body() else {
        return success(cx, None);
    };
    match stream.acquire_default_reader(cx) {
        Ok(reader) => {
            let promise = promise.clone();
            reader.read_all_bytes(
                cx,
                Rc::new(move |cx, bytes| success(cx, Some(bytes))),
                Rc::new(move |cx, error| promise.reject(cx, error)),
            );
        },
        Err(error) => promise.reject_error(cx, error),
    }
}

/// Un `addAll` en marcha.
struct Adding {
    cache: Trusted<Cache>,
    promise: RootedPromise,
    requests: Vec<CachedRequest>,
    responses: RefCell<Vec<Option<CachedResponse>>>,
}

impl Adding {
    fn fetched(self: &Rc<Self>, cx: &mut JSContext, index: usize, response: &Response) -> ErrorResult {
        let cached = response.to_cache(cx);
        if !(200..300).contains(&cached.status) {
            return Err(Error::Type(c"A request has not been successful".to_owned()));
        }
        check_response(&cached)?;
        let adding = self.clone();
        let cached = Cell::new(Some(cached));
        read_body(cx, response, &self.promise, move |cx, body| {
            let Some(cached) = cached.take() else {
                return;
            };
            adding.responses.borrow_mut()[index] = Some(CachedResponse { body, ..cached });
            adding.store_if_complete(cx);
        });
        Ok(())
    }

    fn store_if_complete(&self, cx: &mut JSContext) {
        if self.responses.borrow().iter().any(Option::is_none) {
            return;
        }
        let responses = std::mem::take(&mut *self.responses.borrow_mut());
        let entries = self.requests.iter().cloned();
        let entries = entries.zip(responses.into_iter().flatten()).collect();
        self.cache.root().store(cx, &self.promise, entries);
    }
}

#[derive(JSTraceable, MallocSizeOf)]
struct AddFetched {
    #[ignore_malloc_size_of = "Rc"]
    #[no_trace]
    adding: Rc<Adding>,
    index: usize,
}

impl Callback for AddFetched {
    fn callback(&self, cx: &mut CurrentRealm, value: HandleValue) {
        let Ok(response) = root_from_handlevalue::<Response>(cx, value) else {
            return;
        };
        if let Err(error) = self.adding.fetched(cx, self.index, &response) {
            self.adding.promise.reject_error(cx, error);
        }
    }
}

#[derive(JSTraceable, MallocSizeOf)]
struct AddFailed(
    #[ignore_malloc_size_of = "Rc"]
    #[no_trace]
    Rc<Adding>,
);

impl Callback for AddFailed {
    fn callback(&self, cx: &mut CurrentRealm, value: HandleValue) {
        self.0.promise.reject(cx, value);
    }
}

impl CacheMethods<crate::DomTypeHolder> for Cache {
    /// <https://w3c.github.io/ServiceWorker/#cache-match>
    fn Match(
        &self,
        cx: &mut JSContext,
        request: RequestOrUSVString,
        options: &CacheQueryOptions,
    ) -> RootedPromise {
        self.find(cx, Some(request), options, true, Self::resolve_with_first_match)
    }

    /// <https://w3c.github.io/ServiceWorker/#cache-matchall>
    fn MatchAll(
        &self,
        cx: &mut JSContext,
        request: Option<RequestOrUSVString>,
        options: &CacheQueryOptions,
    ) -> RootedPromise {
        self.find(cx, request, options, false, Self::resolve_with_all_matches)
    }

    /// <https://w3c.github.io/ServiceWorker/#cache-add>
    fn Add(&self, cx: &mut JSContext, request: RequestOrUSVString) -> RootedPromise {
        self.AddAll(cx, vec![request])
    }

    /// <https://w3c.github.io/ServiceWorker/#cache-addAll>
    fn AddAll(&self, cx: &mut JSContext, requests: Vec<RequestOrUSVString>) -> RootedPromise {
        let global = self.global();
        let mut realm = enter_auto_realm(cx, &*global);
        let cx = &mut realm.current_realm();
        let promise = Promise::new_in_realm(cx);

        // Todas se comprueban antes de pedir ninguna.
        let mut objects = Vec::new();
        let mut cached = Vec::new();
        for request in requests {
            let checked = as_request(cx, &global, request).and_then(|object| {
                let request = RequestOrUSVString::Request(object.clone());
                let request = cached_request(cx, &global, request)?;
                check_request(&request)?;
                Ok((object, request))
            });
            match checked {
                Ok((object, request)) => {
                    objects.push(object);
                    cached.push(request);
                },
                Err(error) => {
                    promise.reject_error(cx, error);
                    return promise;
                },
            }
        }

        let adding = Rc::new(Adding {
            cache: Trusted::new(self),
            promise: promise.clone(),
            responses: RefCell::new(vec![None; cached.len()]),
            requests: cached,
        });
        if objects.is_empty() {
            adding.store_if_complete(cx);
        }
        for (index, request) in objects.into_iter().enumerate() {
            let request = RequestOrUSVString::Request(request);
            let response = Fetch(&global, request, &RequestInit::empty(), cx);
            let fetched = AddFetched {
                adding: adding.clone(),
                index,
            };
            let handler = PromiseNativeHandler::new(
                cx,
                &global,
                Some(Box::new(fetched)),
                Some(Box::new(AddFailed(adding.clone()))),
            );
            response.append_native_handler(cx, &handler);
        }
        promise
    }

    /// <https://w3c.github.io/ServiceWorker/#cache-put>
    fn Put(
        &self,
        cx: &mut JSContext,
        request: RequestOrUSVString,
        response: &Response,
    ) -> RootedPromise {
        self.with_request(cx, Some(request), |cx, promise, request| {
            let Some(request) = request else {
                return;
            };
            let cached = response.to_cache(cx);
            if let Err(error) = check_request(&request).and_then(|_| check_response(&cached)) {
                return promise.reject_error(cx, error);
            }
            let cache = Trusted::new(self);
            let entry = Cell::new(Some((request, cached)));
            let stored = promise.clone();
            read_body(cx, response, promise, move |cx, body| {
                if let Some((request, response)) = entry.take() {
                    let response = CachedResponse { body, ..response };
                    let cache = cache.root();
                    cache.store(cx, &stored, vec![(request, response)]);
                }
            });
        })
    }

    /// <https://w3c.github.io/ServiceWorker/#cache-delete>
    fn Delete(
        &self,
        cx: &mut JSContext,
        request: RequestOrUSVString,
        options: &CacheQueryOptions,
    ) -> RootedPromise {
        self.with_request(cx, Some(request), |cx, promise, request| {
            let Some(request) = request else {
                return;
            };
            let message = |callback| CacheStorageThreadMessage::Delete {
                cache_name: self.name.clone(),
                request,
                options: query_options(options),
                callback,
                proxy: self.proxy.clone(),
            };
            ask_cache_storage(cx, promise, message, |cx, promise, response| {
                let CacheStorageThreadResponse::Found(found) = response else {
                    return Err(unexpected_answer());
                };
                promise.resolve_native(cx, &found.map_err(cache_error)?);
                Ok(())
            });
        })
    }

    /// <https://w3c.github.io/ServiceWorker/#dom-cache-keys>
    fn Keys(
        &self,
        cx: &mut JSContext,
        request: Option<RequestOrUSVString>,
        options: &CacheQueryOptions,
    ) -> RootedPromise {
        self.with_request(cx, request, |cx, promise, request| {
            let message = |callback| CacheStorageThreadMessage::Keys {
                cache_name: self.name.clone(),
                request,
                options: query_options(options),
                callback,
                proxy: self.proxy.clone(),
            };
            ask_cache_storage(cx, promise, message, |cx, promise, response| {
                let CacheStorageThreadResponse::Keys(found) = response else {
                    return Err(unexpected_answer());
                };
                let global = promise.global();
                let mut requests = Vec::new();
                for request in found.map_err(cache_error)? {
                    requests.push(Request::from_cache(cx, &global, request));
                }
                promise.resolve_native(cx, &requests);
                Ok(())
            });
        })
    }
}
