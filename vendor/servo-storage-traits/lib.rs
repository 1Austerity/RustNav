/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::time::Duration;

use log::warn;
use malloc_size_of::malloc_size_of_is_0;
use profile_traits::generic_callback::GenericCallback as ProfiledCallback;
use serde::{Deserialize, Serialize};
use servo_base::generic_channel::{self, GenericCallback, GenericSend, GenericSender, SendResult};
use servo_url::{ImmutableOrigin, ServoUrl};
use uuid::Uuid;

use crate::cache_storage::{CacheStorageThreadMessage, CacheStorageThreadResponse};
use crate::client_storage::{
    ClientStorageThreadHandle, ClientStorageThreadMessage, StorageIdentifier, StorageProxyMap,
    StoredDatabase,
};
use crate::indexeddb::{BackendResult, IndexedDBThreadMsg, SyncOperation};
use crate::webstorage_thread::{OriginDescriptor, WebStorageThreadMsg, WebStorageType};

pub mod cache_storage;
pub mod client_storage;
pub mod indexeddb;
pub mod webstorage_thread;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StorageThreads {
    client_storage_thread: GenericSender<ClientStorageThreadMessage>,
    idb_thread: GenericSender<IndexedDBThreadMsg>,
    web_storage_thread: GenericSender<WebStorageThreadMsg>,
    cache_storage_thread: GenericSender<CacheStorageThreadMessage>,
}

impl StorageThreads {
    pub fn new(
        client_storage_thread: GenericSender<ClientStorageThreadMessage>,
        idb_thread: GenericSender<IndexedDBThreadMsg>,
        web_storage_thread: GenericSender<WebStorageThreadMsg>,
        cache_storage_thread: GenericSender<CacheStorageThreadMessage>,
    ) -> StorageThreads {
        StorageThreads {
            client_storage_thread,
            idb_thread,
            web_storage_thread,
            cache_storage_thread,
        }
    }

    pub fn persisted(
        &self,
        origin: ImmutableOrigin,
        sender: GenericCallback<Result<bool, String>>,
    ) -> SendResult {
        self.client_storage_thread
            .send(ClientStorageThreadMessage::Persisted { origin, sender })
    }

    pub fn persist(
        &self,
        origin: ImmutableOrigin,
        permission_granted: bool,
        sender: GenericCallback<Result<bool, String>>,
    ) -> SendResult {
        self.client_storage_thread
            .send(ClientStorageThreadMessage::Persist {
                origin,
                permission_granted,
                sender,
            })
    }

    pub fn estimate(
        &self,
        origin: ImmutableOrigin,
        sender: GenericCallback<Result<(u64, u64), String>>,
    ) -> SendResult {
        self.client_storage_thread
            .send(ClientStorageThreadMessage::Estimate { origin, sender })
    }

    pub fn client_storage_handle(&self) -> ClientStorageThreadHandle {
        self.client_storage_thread.clone().into()
    }

    /// Cambio local de Oxido: las bases de datos (IndexedDB y `caches`) de todas las webs.
    pub fn databases(&self) -> Vec<StoredDatabase> {
        match self.client_storage_handle().databases().recv() {
            Ok(Ok(databases)) => databases,
            error => {
                warn!("Failed to list the databases of the sites: {error:?}");
                Vec::new()
            },
        }
    }

    /// Cambio local de Oxido: borra una base de datos, pasando por quien la tiene abierta.
    pub fn delete_database(&self, database: StoredDatabase) {
        let proxy = StorageProxyMap {
            bottle_id: database.bottle_id,
            handle: self.client_storage_handle(),
        };
        let (sender, receiver) = generic_channel::channel().unwrap();
        let is_sent = if database.identifier == StorageIdentifier::Caches.as_str() {
            let callback = GenericCallback::new(move |_: Result<CacheStorageThreadResponse, _>| {
                let _ = sender.send(());
            });
            self.cache_storage_thread
                .send(CacheStorageThreadMessage::DeleteCache {
                    cache_name: database.name,
                    callback: callback.expect("Could not create a callback"),
                    proxy,
                })
        } else {
            let Ok(origin) = ServoUrl::parse(&database.origin).map(|url| url.origin()) else {
                return;
            };
            let callback = ProfiledCallback::new(move |_: Result<BackendResult<u64>, _>| {
                let _ = sender.send(());
            });
            self.idb_thread
                .send(IndexedDBThreadMsg::Sync(SyncOperation::DeleteDatabase(
                    callback.expect("Could not create a callback"),
                    origin,
                    database.name,
                    proxy,
                    Uuid::new_v4(),
                )))
        };
        // Una página que no suelte su base de datos no puede dejar esperando al navegador.
        if is_sent.is_ok() {
            let _ = receiver.try_recv_timeout(Duration::from_secs(2));
        }
    }

    // TODO: Consider changing to `webstorage_sites`
    pub fn webstorage_origins(&self, storage_type: WebStorageType) -> Vec<OriginDescriptor> {
        let (sender, receiver) = generic_channel::channel().unwrap();
        let _ = self
            .web_storage_thread
            .send(WebStorageThreadMsg::ListOrigins(sender, storage_type));
        receiver.recv().unwrap()
    }

    pub fn clear_webstorage_for_sites(&self, storage_type: WebStorageType, sites: &[&str]) {
        let sites = sites.iter().map(|site| site.to_string()).collect();
        let (sender, receiver) = generic_channel::channel().unwrap();
        let _ = self
            .web_storage_thread
            .send(WebStorageThreadMsg::ClearDataForSites(
                sender,
                storage_type,
                sites,
            ));
        let _ = receiver.recv();
    }
}

impl GenericSend<ClientStorageThreadMessage> for StorageThreads {
    fn send(&self, msg: ClientStorageThreadMessage) -> SendResult {
        self.client_storage_thread.send(msg)
    }

    fn sender(&self) -> GenericSender<ClientStorageThreadMessage> {
        self.client_storage_thread.clone()
    }
}

impl GenericSend<IndexedDBThreadMsg> for StorageThreads {
    fn send(&self, msg: IndexedDBThreadMsg) -> SendResult {
        self.idb_thread.send(msg)
    }

    fn sender(&self) -> GenericSender<IndexedDBThreadMsg> {
        self.idb_thread.clone()
    }
}

impl GenericSend<WebStorageThreadMsg> for StorageThreads {
    fn send(&self, msg: WebStorageThreadMsg) -> SendResult {
        self.web_storage_thread.send(msg)
    }

    fn sender(&self) -> GenericSender<WebStorageThreadMsg> {
        self.web_storage_thread.clone()
    }
}

impl GenericSend<CacheStorageThreadMessage> for StorageThreads {
    fn send(&self, msg: CacheStorageThreadMessage) -> SendResult {
        self.cache_storage_thread.send(msg)
    }

    fn sender(&self) -> GenericSender<CacheStorageThreadMessage> {
        self.cache_storage_thread.clone()
    }
}

// Ignore the sub-fields
malloc_size_of_is_0!(StorageThreads);
