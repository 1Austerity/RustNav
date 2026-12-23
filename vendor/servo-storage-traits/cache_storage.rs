/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::ops::{Deref, DerefMut};

use malloc_size_of_derive::MallocSizeOf;
use serde::{Deserialize, Serialize};
use servo_base::generic_channel::{GenericCallback, GenericSender};
use servo_url::{ImmutableOrigin, ServoUrl};

use crate::client_storage::StorageProxyMap;

#[derive(Debug, Deserialize, Serialize)]
pub enum CacheStorageError<T> {
    Internal(T),
}

#[derive(Clone, Debug, Deserialize, MallocSizeOf, Serialize)]
pub struct CacheStorageThreadHandle {
    sender: GenericSender<CacheStorageThreadMessage>,
}

impl CacheStorageThreadHandle {
    pub fn new(sender: GenericSender<CacheStorageThreadMessage>) -> Self {
        CacheStorageThreadHandle { sender }
    }
}

impl From<CacheStorageThreadHandle> for GenericSender<CacheStorageThreadMessage> {
    fn from(handle: CacheStorageThreadHandle) -> Self {
        handle.sender
    }
}

impl From<GenericSender<CacheStorageThreadMessage>> for CacheStorageThreadHandle {
    fn from(sender: GenericSender<CacheStorageThreadMessage>) -> Self {
        CacheStorageThreadHandle::new(sender)
    }
}

impl Deref for CacheStorageThreadHandle {
    type Target = GenericSender<CacheStorageThreadMessage>;

    fn deref(&self) -> &Self::Target {
        &self.sender
    }
}

impl DerefMut for CacheStorageThreadHandle {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.sender
    }
}
/// Cambio local de Oxido, como todo lo que sigue: el almacén guarda respuestas de verdad.
///
/// Lo que se guarda de una petición: lo que hace falta para volver a encontrarla.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CachedRequest {
    pub url: ServoUrl,
    pub method: String,
    pub headers: Vec<(String, Vec<u8>)>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum CachedResponseType {
    Basic,
    Cors,
    Default,
    Error,
    Opaque,
    OpaqueRedirect,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CachedResponse {
    pub response_type: CachedResponseType,
    pub url: Option<ServoUrl>,
    pub redirected: bool,
    pub status: u16,
    pub status_text: Vec<u8>,
    pub headers: Vec<(String, Vec<u8>)>,
    pub body: Option<Vec<u8>>,
}

/// <https://w3c.github.io/ServiceWorker/#dictdef-cachequeryoptions>
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct CacheQueryOptions {
    pub ignore_search: bool,
    pub ignore_method: bool,
    pub ignore_vary: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum CacheFailure {
    /// Dos peticiones de la misma tanda son la misma.
    Duplicated,
    /// No cabe en la cuota de la web.
    Full,
    Internal(String),
}

type CacheCallback = GenericCallback<CacheStorageThreadResponse>;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum CacheStorageThreadMessage {
    /// <https://w3c.github.io/ServiceWorker/#cache-storage-has>
    HasCache {
        cache_name: String,
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    /// <https://w3c.github.io/ServiceWorker/#cache-storage-open>
    OpenCache {
        cache_name: String,
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    /// <https://w3c.github.io/ServiceWorker/#cache-storage-delete>
    DeleteCache {
        cache_name: String,
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    /// <https://w3c.github.io/ServiceWorker/#cache-storage-keys>
    CacheNames {
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    /// <https://w3c.github.io/ServiceWorker/#cache-matchall>
    Match {
        /// `None`: en todas, por orden.
        cache_name: Option<String>,
        /// `None`: lo que haya.
        request: Option<CachedRequest>,
        options: CacheQueryOptions,
        /// Si basta con la primera respuesta.
        only_first: bool,
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    /// <https://w3c.github.io/ServiceWorker/#batch-cache-operations-algorithm>
    Put {
        cache_name: String,
        /// Para comprobar su cuota.
        origin: ImmutableOrigin,
        entries: Vec<(CachedRequest, CachedResponse)>,
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    /// <https://w3c.github.io/ServiceWorker/#cache-delete>
    Delete {
        cache_name: String,
        request: CachedRequest,
        options: CacheQueryOptions,
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    /// <https://w3c.github.io/ServiceWorker/#cache-keys>
    Keys {
        cache_name: String,
        request: Option<CachedRequest>,
        options: CacheQueryOptions,
        callback: CacheCallback,
        proxy: StorageProxyMap,
    },
    Exit(GenericSender<()>),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum CacheStorageThreadResponse {
    /// Para `HasCache`, `DeleteCache` y `Delete`.
    Found(Result<bool, CacheFailure>),
    /// Para `OpenCache` y `Put`.
    Done(Result<(), CacheFailure>),
    CacheNames(Result<Vec<String>, CacheFailure>),
    Matches(Result<Vec<CachedResponse>, CacheFailure>),
    Keys(Result<Vec<CachedRequest>, CacheFailure>),
}
