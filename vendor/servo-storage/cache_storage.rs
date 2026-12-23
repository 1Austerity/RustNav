/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! El almacén de `caches`: <https://w3c.github.io/ServiceWorker/#cache-objects>.
//!
//! Cambio local de Oxido: el original solo recordaba los nombres, y en memoria. Cada caché es una
//! base de datos SQLite en la carpeta que le asigna `ClientStorage`, que es también quien sabe qué
//! cachés tiene cada origen.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread;

use log::{error, warn};
use rusqlite::{Connection, params};
use servo_base::generic_channel::{self, GenericCallback, GenericReceiver};
use servo_url::ImmutableOrigin;
use storage_traits::cache_storage::{
    CacheFailure, CacheQueryOptions, CacheStorageThreadHandle, CacheStorageThreadMessage,
    CacheStorageThreadResponse, CachedRequest, CachedResponse,
};
use storage_traits::client_storage::StorageProxyMap;
use url::Position;

/// Las bases de datos que se dejan abiertas. Una web puede tener cientos de cachés.
const MAX_OPEN: usize = 16;

/// Lo que puede guardar una web entre dos medidas de lo que ocupa, que recorren sus carpetas.
const MAX_UNMEASURED: u64 = 64 * 1024 * 1024;

type CacheResult<T> = Result<T, CacheFailure>;

fn internal(error: impl std::fmt::Debug) -> CacheFailure {
    CacheFailure::Internal(format!("{error:?}"))
}

/// Las parejas de petición y respuesta de una caché.
struct Cache(Connection);

impl Cache {
    fn open(directory: &Path) -> rusqlite::Result<Cache> {
        let connection = Connection::open(directory.join("cache.sqlite"))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        // `path` es la dirección sin la consulta, para buscar con `ignoreSearch`.
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS entries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL,
                path TEXT NOT NULL,
                request BLOB NOT NULL,
                response BLOB NOT NULL,
                body BLOB
            );
            CREATE INDEX IF NOT EXISTS entries_path ON entries (path);",
        )?;
        Ok(Cache(connection))
    }

    /// <https://w3c.github.io/ServiceWorker/#query-cache>
    ///
    /// Las respuestas van sin cuerpo.
    fn query(
        connection: &Connection,
        request: Option<&CachedRequest>,
        options: CacheQueryOptions,
        only_first: bool,
    ) -> CacheResult<Vec<(i64, CachedRequest, CachedResponse)>> {
        let mut found = Vec::new();
        if request.is_some_and(|request| !options.ignore_method && request.method != "GET") {
            return Ok(found);
        }
        let mut statement = connection
            .prepare_cached(
                "SELECT id, request, response FROM entries
                 WHERE (?1 IS NULL OR path = ?1) AND (?2 IS NULL OR url = ?2) ORDER BY id",
            )
            .map_err(internal)?;
        let path = request.map(|request| &request.url[..Position::AfterPath]);
        let url = request
            .filter(|_| !options.ignore_search)
            .map(|request| &request.url[..Position::AfterQuery]);
        let mut rows = statement.query(params![path, url]).map_err(internal)?;
        while let Some(row) = rows.next().map_err(internal)? {
            let read = |column| -> CacheResult<Vec<u8>> { row.get(column).map_err(internal) };
            let cached_request: CachedRequest =
                postcard::from_bytes(&read(1)?).map_err(internal)?;
            let cached_response: CachedResponse =
                postcard::from_bytes(&read(2)?).map_err(internal)?;
            if request.is_some_and(|request| {
                !options.ignore_vary && !same_variant(request, &cached_request, &cached_response)
            }) {
                continue;
            }
            found.push((row.get(0).map_err(internal)?, cached_request, cached_response));
            if only_first {
                break;
            }
        }
        Ok(found)
    }

    fn matches(
        &self,
        request: Option<&CachedRequest>,
        options: CacheQueryOptions,
        only_first: bool,
    ) -> CacheResult<Vec<CachedResponse>> {
        Self::query(&self.0, request, options, only_first)?
            .into_iter()
            .map(|(id, _, mut response)| {
                response.body = self
                    .0
                    .query_row("SELECT body FROM entries WHERE id = ?1", [id], |row| {
                        row.get(0)
                    })
                    .map_err(internal)?;
                Ok(response)
            })
            .collect()
    }

    /// <https://w3c.github.io/ServiceWorker/#batch-cache-operations-algorithm>: o todas o ninguna.
    fn put(&mut self, entries: Vec<(CachedRequest, CachedResponse)>) -> CacheResult<()> {
        let transaction = self.0.transaction().map_err(internal)?;
        let mut added = Vec::new();
        for (request, mut response) in entries {
            let options = CacheQueryOptions::default();
            for (id, ..) in Self::query(&transaction, Some(&request), options, false)? {
                if added.contains(&id) {
                    return Err(CacheFailure::Duplicated);
                }
                transaction
                    .execute("DELETE FROM entries WHERE id = ?1", [id])
                    .map_err(internal)?;
            }
            let body = response.body.take();
            transaction
                .execute(
                    "INSERT INTO entries (url, path, request, response, body)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        &request.url[..Position::AfterQuery],
                        &request.url[..Position::AfterPath],
                        postcard::to_stdvec(&request).map_err(internal)?,
                        postcard::to_stdvec(&response).map_err(internal)?,
                        body,
                    ],
                )
                .map_err(internal)?;
            added.push(transaction.last_insert_rowid());
        }
        transaction.commit().map_err(internal)
    }

    fn delete(&mut self, request: &CachedRequest, options: CacheQueryOptions) -> CacheResult<bool> {
        let transaction = self.0.transaction().map_err(internal)?;
        let found = Self::query(&transaction, Some(request), options, false)?;
        for (id, ..) in &found {
            transaction
                .execute("DELETE FROM entries WHERE id = ?1", [id])
                .map_err(internal)?;
        }
        transaction.commit().map_err(internal)?;
        Ok(!found.is_empty())
    }
}

/// Los pasos sobre `Vary` de <https://w3c.github.io/ServiceWorker/#request-matches-cached-item>.
fn same_variant(request: &CachedRequest, cached: &CachedRequest, response: &CachedResponse) -> bool {
    let value = |request: &CachedRequest, name: &str| -> Vec<Vec<u8>> {
        request
            .headers
            .iter()
            .filter(|(other, _)| other.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    };
    response
        .headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("vary"))
        .flat_map(|(_, value)| value.split(|byte| *byte == b','))
        .filter_map(|name| std::str::from_utf8(name).ok())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .all(|name| name != "*" && value(request, name) == value(cached, name))
}

#[derive(Default)]
struct Caches {
    open: HashMap<(i64, String), Cache>,
    /// Lo guardado en cada botella desde la última medida.
    unmeasured: HashMap<i64, u64>,
}

impl Caches {
    fn names(&self, proxy: &StorageProxyMap) -> CacheResult<Vec<String>> {
        let names = proxy.handle.database_names(proxy.bottle_id).recv();
        names.map_err(internal)?.map_err(internal)
    }

    fn has(&self, proxy: &StorageProxyMap, name: &str) -> CacheResult<bool> {
        let key = (proxy.bottle_id, name.to_owned());
        Ok(self.open.contains_key(&key) || self.names(proxy)?.iter().any(|other| other == name))
    }

    /// Abre la caché, y la crea si hace falta.
    fn open(&mut self, proxy: &StorageProxyMap, name: &str) -> CacheResult<&mut Cache> {
        let key = (proxy.bottle_id, name.to_owned());
        if !self.open.contains_key(&key) {
            let directory = proxy
                .handle
                .create_database(proxy.bottle_id, name.to_owned())
                .recv();
            let (directory, _) = directory.map_err(internal)?.map_err(internal)?;
            // Alguien puede haber borrado la carpeta a mano.
            std::fs::create_dir_all(&directory).map_err(internal)?;
            let cache = Cache::open(&directory).map_err(internal)?;
            if self.open.len() >= MAX_OPEN {
                self.open.clear();
            }
            self.open.insert(key.clone(), cache);
        }
        Ok(self.open.get_mut(&key).expect("se acaba de abrir"))
    }

    /// `None` si no existe, o si ya se ha borrado.
    fn existing(&mut self, proxy: &StorageProxyMap, name: &str) -> CacheResult<Option<&mut Cache>> {
        if !self.has(proxy, name)? {
            return Ok(None);
        }
        self.open(proxy, name).map(Some)
    }

    /// <https://storage.spec.whatwg.org/#storage-quota>
    fn check_quota(
        &mut self,
        proxy: &StorageProxyMap,
        origin: ImmutableOrigin,
        entries: &[(CachedRequest, CachedResponse)],
    ) -> CacheResult<()> {
        let bodies = entries.iter().filter_map(|(_, response)| response.body.as_ref());
        let size: u64 = bodies.map(|body| body.len() as u64).sum();
        let unmeasured = self.unmeasured.entry(proxy.bottle_id);
        let unmeasured = unmeasured.or_insert(MAX_UNMEASURED);
        *unmeasured += size;
        if *unmeasured < MAX_UNMEASURED {
            return Ok(());
        }
        let (callback, receiver) = GenericCallback::new_blocking().map_err(internal)?;
        proxy.handle.estimate(origin, callback).map_err(internal)?;
        let estimate = receiver.recv().map_err(internal)?;
        let (usage, quota) = estimate.map_err(internal)?;
        if usage + size > quota {
            return Err(CacheFailure::Full);
        }
        *unmeasured = size;
        Ok(())
    }

    fn delete(&mut self, proxy: &StorageProxyMap, name: &str) -> CacheResult<bool> {
        if !self.has(proxy, name)? {
            return Ok(false);
        }
        // Windows no borra un archivo abierto.
        self.open.remove(&(proxy.bottle_id, name.to_owned()));
        let deleted = proxy
            .handle
            .delete_database(proxy.bottle_id, name.to_owned())
            .recv();
        deleted.map_err(internal)?.map_err(internal)?;
        Ok(true)
    }

    fn matches(
        &mut self,
        proxy: &StorageProxyMap,
        name: Option<String>,
        request: Option<&CachedRequest>,
        options: CacheQueryOptions,
        only_first: bool,
    ) -> CacheResult<Vec<CachedResponse>> {
        let names = match name {
            Some(name) => vec![name],
            None => self.names(proxy)?,
        };
        let mut found = Vec::new();
        for name in names {
            if let Some(cache) = self.existing(proxy, &name)? {
                found.extend(cache.matches(request, options, only_first)?);
            }
            if only_first && !found.is_empty() {
                break;
            }
        }
        Ok(found)
    }

    /// `false` cuando hay que terminar.
    fn handle(&mut self, message: CacheStorageThreadMessage) -> bool {
        let (callback, response) = match message {
            CacheStorageThreadMessage::HasCache {
                cache_name,
                callback,
                proxy,
            } => (
                callback,
                CacheStorageThreadResponse::Found(self.has(&proxy, &cache_name)),
            ),
            CacheStorageThreadMessage::OpenCache {
                cache_name,
                callback,
                proxy,
            } => (
                callback,
                CacheStorageThreadResponse::Done(self.open(&proxy, &cache_name).map(|_| ())),
            ),
            CacheStorageThreadMessage::DeleteCache {
                cache_name,
                callback,
                proxy,
            } => (
                callback,
                CacheStorageThreadResponse::Found(self.delete(&proxy, &cache_name)),
            ),
            CacheStorageThreadMessage::CacheNames { callback, proxy } => (
                callback,
                CacheStorageThreadResponse::CacheNames(self.names(&proxy)),
            ),
            CacheStorageThreadMessage::Match {
                cache_name,
                request,
                options,
                only_first,
                callback,
                proxy,
            } => {
                let found = self.matches(&proxy, cache_name, request.as_ref(), options, only_first);
                (callback, CacheStorageThreadResponse::Matches(found))
            },
            CacheStorageThreadMessage::Put {
                cache_name,
                origin,
                entries,
                callback,
                proxy,
            } => {
                let done = self
                    .check_quota(&proxy, origin, &entries)
                    .and_then(|_| self.existing(&proxy, &cache_name))
                    .and_then(|cache| cache.ok_or_else(|| internal("the cache has been deleted")))
                    .and_then(|cache| cache.put(entries));
                (callback, CacheStorageThreadResponse::Done(done))
            },
            CacheStorageThreadMessage::Delete {
                cache_name,
                request,
                options,
                callback,
                proxy,
            } => {
                let found = self.existing(&proxy, &cache_name).and_then(|cache| {
                    cache.map_or(Ok(false), |cache| cache.delete(&request, options))
                });
                (callback, CacheStorageThreadResponse::Found(found))
            },
            CacheStorageThreadMessage::Keys {
                cache_name,
                request,
                options,
                callback,
                proxy,
            } => {
                let found = self.existing(&proxy, &cache_name).and_then(|cache| {
                    let Some(cache) = cache else {
                        return Ok(Vec::new());
                    };
                    let found = Cache::query(&cache.0, request.as_ref(), options, false)?;
                    Ok(found.into_iter().map(|(_, request, _)| request).collect())
                });
                (callback, CacheStorageThreadResponse::Keys(found))
            },
            CacheStorageThreadMessage::Exit(sender) => {
                self.open.clear();
                let _ = sender.send(());
                return false;
            },
        };
        if callback.send(response).is_err() {
            error!("Failed to send a CacheStorage response to script.");
        }
        true
    }
}

pub trait CacheStorageThreadFactory {
    fn new(config_dir: Option<PathBuf>, temporary_storage: bool) -> Self;
}

impl CacheStorageThreadFactory for CacheStorageThreadHandle {
    // Las carpetas las decide `ClientStorage`.
    fn new(_config_dir: Option<PathBuf>, _temporary_storage: bool) -> CacheStorageThreadHandle {
        let (generic_sender, generic_receiver) = generic_channel::channel().unwrap();
        thread::Builder::new()
            .name("CacheStorageThread".to_owned())
            .spawn(move || run(generic_receiver))
            .expect("Thread spawning failed");

        CacheStorageThreadHandle::new(generic_sender)
    }
}

fn run(receiver: GenericReceiver<CacheStorageThreadMessage>) {
    let mut caches = Caches::default();
    loop {
        match receiver.recv() {
            Ok(message) => {
                if !caches.handle(message) {
                    break;
                }
            },
            Err(generic_channel::ReceiveError::Disconnected) => break,
            Err(error) => warn!("Error in CacheStorage thread: {error:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use servo_url::ServoUrl;
    use storage_traits::cache_storage::CachedResponseType;
    use storage_traits::client_storage::{
        ClientStorageThreadHandle, StorageIdentifier, StorageType,
    };

    use super::*;
    use crate::client_storage::ClientStorageThreadFactory;

    struct Site {
        caches: CacheStorageThreadHandle,
        proxy: StorageProxyMap,
        origin: ImmutableOrigin,
    }

    impl Site {
        fn new(directory: &Path, address: &str) -> Site {
            let client: ClientStorageThreadHandle =
                ClientStorageThreadFactory::new(Some(directory.to_owned()), false);
            let origin = ServoUrl::parse(address).unwrap().origin();
            let proxy = client.obtain_a_storage_bottle_map(
                StorageType::Local,
                None,
                StorageIdentifier::Caches,
                origin.clone(),
            );
            Site {
                caches: CacheStorageThreadFactory::new(None, false),
                proxy: proxy.recv().unwrap().unwrap(),
                origin,
            }
        }

        fn ask(
            &self,
            message: impl FnOnce(
                String,
                StorageProxyMap,
                GenericCallback<CacheStorageThreadResponse>,
            ) -> CacheStorageThreadMessage,
        ) -> CacheStorageThreadResponse {
            let (callback, receiver) = GenericCallback::new_blocking().unwrap();
            let message = message("v1".to_owned(), self.proxy.clone(), callback);
            self.caches.send(message).unwrap();
            receiver.recv().unwrap()
        }

        fn open(&self) {
            let opened = self.ask(|cache_name, proxy, callback| {
                CacheStorageThreadMessage::OpenCache {
                    cache_name,
                    callback,
                    proxy,
                }
            });
            assert!(matches!(opened, CacheStorageThreadResponse::Done(Ok(()))));
        }

        fn put(&self, entries: Vec<(CachedRequest, CachedResponse)>) -> CacheResult<()> {
            let origin = self.origin.clone();
            match self.ask(|cache_name, proxy, callback| CacheStorageThreadMessage::Put {
                cache_name,
                origin,
                entries,
                callback,
                proxy,
            }) {
                CacheStorageThreadResponse::Done(done) => done,
                other => panic!("{other:?}"),
            }
        }

        /// Los cuerpos de lo que se encuentra.
        fn find(&self, request: CachedRequest, options: CacheQueryOptions) -> Vec<String> {
            match self.ask(|cache_name, proxy, callback| CacheStorageThreadMessage::Match {
                cache_name: Some(cache_name),
                request: Some(request),
                options,
                only_first: false,
                callback,
                proxy,
            }) {
                CacheStorageThreadResponse::Matches(Ok(found)) => found
                    .into_iter()
                    .map(|response| String::from_utf8(response.body.unwrap()).unwrap())
                    .collect(),
                other => panic!("{other:?}"),
            }
        }

        fn names(&self) -> Vec<String> {
            let names = self.ask(|_, proxy, callback| CacheStorageThreadMessage::CacheNames {
                callback,
                proxy,
            });
            match names {
                CacheStorageThreadResponse::CacheNames(names) => names.unwrap(),
                other => panic!("{other:?}"),
            }
        }
    }

    fn request(address: &str) -> CachedRequest {
        CachedRequest {
            url: ServoUrl::parse(address).unwrap(),
            method: "GET".to_owned(),
            headers: Vec::new(),
        }
    }

    fn with_language(address: &str, language: &str) -> CachedRequest {
        CachedRequest {
            headers: vec![("accept-language".to_owned(), language.into())],
            ..request(address)
        }
    }

    fn response(body: &str) -> CachedResponse {
        CachedResponse {
            response_type: CachedResponseType::Basic,
            url: None,
            redirected: false,
            status: 200,
            status_text: b"OK".to_vec(),
            headers: Vec::new(),
            body: Some(body.into()),
        }
    }

    const EXACT: CacheQueryOptions = CacheQueryOptions {
        ignore_search: false,
        ignore_method: false,
        ignore_vary: false,
    };

    #[test]
    fn what_is_stored_survives_and_is_not_shared() {
        let directory = tempfile::tempdir().unwrap();
        let address = "https://a.test/juego.data?v=1";
        {
            let site = Site::new(directory.path(), "https://a.test/");
            site.open();
            site.put(vec![(request(address), response("uno"))]).unwrap();
            // Lo mismo otra vez sustituye a lo anterior.
            site.put(vec![(request(address), response("dos"))]).unwrap();
            assert_eq!(site.find(request(address), EXACT), ["dos"]);
        }
        let again = Site::new(directory.path(), "https://a.test/");
        assert_eq!(again.names(), ["v1"]);
        assert_eq!(again.find(request(address), EXACT), ["dos"]);
        let other = Site::new(directory.path(), "https://b.test/");
        assert!(other.names().is_empty());
        assert!(other.find(request(address), EXACT).is_empty());
    }

    #[test]
    fn requests_match_as_the_standard_says() {
        let directory = tempfile::tempdir().unwrap();
        let site = Site::new(directory.path(), "https://a.test/");
        site.open();
        let varying = |body| CachedResponse {
            headers: vec![("vary".to_owned(), b"Accept-Language".to_vec())],
            ..response(body)
        };
        site.put(vec![
            (request("https://a.test/p?x=1"), response("uno")),
            (request("https://a.test/p?x=2#f"), response("dos")),
            (with_language("https://a.test/v", "es"), varying("hola")),
            (with_language("https://a.test/v", "en"), varying("hello")),
        ])
        .unwrap();
        let find = |request, options| site.find(request, options);
        assert_eq!(find(request("https://a.test/p?x=2"), EXACT), ["dos"]);
        assert!(find(request("https://a.test/p"), EXACT).is_empty());
        let ignore_search = CacheQueryOptions {
            ignore_search: true,
            ..EXACT
        };
        assert_eq!(find(request("https://a.test/p"), ignore_search), ["uno", "dos"]);
        assert_eq!(find(with_language("https://a.test/v", "en"), EXACT), ["hello"]);
        assert!(find(with_language("https://a.test/v", "fr"), EXACT).is_empty());
        let ignore_vary = CacheQueryOptions {
            ignore_vary: true,
            ..EXACT
        };
        assert_eq!(
            find(request("https://a.test/v"), ignore_vary),
            ["hola", "hello"]
        );
        let head = CachedRequest {
            method: "HEAD".to_owned(),
            ..request("https://a.test/p?x=1")
        };
        assert!(find(head.clone(), EXACT).is_empty());
        let ignore_method = CacheQueryOptions {
            ignore_method: true,
            ..EXACT
        };
        assert_eq!(find(head, ignore_method), ["uno"]);
    }

    #[test]
    fn a_batch_is_stored_whole_or_not_at_all() {
        let directory = tempfile::tempdir().unwrap();
        let site = Site::new(directory.path(), "https://a.test/");
        site.open();
        let address = "https://a.test/p";
        site.put(vec![(request(address), response("antes"))]).unwrap();
        let repeated = site.put(vec![
            (request("https://a.test/otra"), response("otra")),
            (request(address), response("uno")),
            (request(address), response("dos")),
        ]);
        assert!(matches!(repeated, Err(CacheFailure::Duplicated)));
        assert_eq!(site.find(request(address), EXACT), ["antes"]);
        assert!(site.find(request("https://a.test/otra"), EXACT).is_empty());
    }

    #[test]
    fn a_deleted_cache_leaves_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let site = Site::new(directory.path(), "https://a.test/");
        site.open();
        site.put(vec![(request("https://a.test/p"), response("uno"))])
            .unwrap();
        let databases = site.proxy.handle.databases().recv().unwrap().unwrap();
        assert_eq!(databases.len(), 1);
        assert_eq!(databases[0].origin, "https://a.test");
        assert_eq!(databases[0].identifier, "caches");
        let deleted = site.ask(|cache_name, proxy, callback| {
            CacheStorageThreadMessage::DeleteCache {
                cache_name,
                callback,
                proxy,
            }
        });
        assert!(matches!(
            deleted,
            CacheStorageThreadResponse::Found(Ok(true))
        ));
        assert!(site.names().is_empty());
        assert!(site.find(request("https://a.test/p"), EXACT).is_empty());
        let bottles = directory.path().join("clientstorage/default_v1/bottles");
        let clusters = std::fs::read_dir(bottles).unwrap();
        let left = clusters.flat_map(|cluster| std::fs::read_dir(cluster.unwrap().path()).unwrap());
        assert_eq!(left.count(), 0);
    }
}
