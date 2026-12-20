/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: los datos de los índices.
//!
//! La página calcula las claves de cada registro al guardarlo, porque solo ella sabe leer el valor, y
//! aquí se apuntan en `index_data`. Un índice creado sobre un almacén que ya tenía registros, o por
//! una versión que no los apuntaba, se rellena la primera vez que se consulta.

use rusqlite::types::Value;
use rusqlite::{Connection, Error, OptionalExtension, params, params_from_iter};
use servo_base::generic_channel;
use storage_traits::indexeddb::{
    CursorStep, IndexFill, IndexSource, IndexedDBKeyRange, IndexedDBKeyType,
};

use super::{encoding, object_store_index_model};

/// Cuántos registros se piden de una vez a la página al rellenar un índice.
const FILL_BATCH: usize = 64;

/// Clave, clave principal y datos.
pub(super) type Row = (Vec<u8>, Vec<u8>, Vec<u8>);

pub(super) fn create_tables(connection: &Connection) -> Result<(), Error> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS index_ready (index_id INTEGER NOT NULL PRIMARY KEY);
         CREATE INDEX IF NOT EXISTS index_data_by_record
             ON index_data (object_store_id, object_data_key);",
    )
}

fn find(
    connection: &Connection,
    store: i32,
    name: &str,
) -> Result<object_store_index_model::Model, Error> {
    connection.query_row(
        "SELECT * FROM object_store_index WHERE name = ? AND object_store_id = ?",
        params![name, store],
        |row| object_store_index_model::Model::try_from(row),
    )
}

fn mark_ready(connection: &Connection, index: i32) -> Result<(), Error> {
    connection
        .execute("INSERT OR IGNORE INTO index_ready VALUES (?)", [index])
        .map(|_| ())
}

/// Un índice recién creado está completo si su almacén está vacío.
pub(super) fn created(connection: &Connection, store: i32, name: &str) -> Result<(), Error> {
    let has_records: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM object_data WHERE object_store_id = ?)",
        [store],
        |row| row.get(0),
    )?;
    if !has_records {
        mark_ready(connection, find(connection, store, name)?.id)?;
    }
    Ok(())
}

pub(super) fn deleting(connection: &Connection, store: i32, name: &str) -> Result<(), Error> {
    let Some(index) = find(connection, store, name).optional()? else {
        return Ok(());
    };
    connection.execute("DELETE FROM index_data WHERE index_id = ?", [index.id])?;
    connection.execute("DELETE FROM index_ready WHERE index_id = ?", [index.id])?;
    Ok(())
}

/// Comprueba si guardar estas claves repetiría una en un índice que no lo admite.
pub(super) fn conflicts(
    connection: &Connection,
    store: i32,
    primary_key: &[u8],
    index_keys: &[(String, Vec<IndexedDBKeyType>)],
) -> Result<bool, Error> {
    for (name, keys) in index_keys {
        if keys.is_empty() {
            continue;
        }
        let Some(index) = find(connection, store, name).optional()? else {
            continue;
        };
        if !index.unique_index {
            continue;
        }
        let mut stmt = connection.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM index_data WHERE index_id = ? AND value = ? AND object_data_key <> ?)",
        )?;
        for key in keys {
            if stmt.query_row(
                params![index.id, encoding::serialize(key), primary_key],
                |row| row.get(0),
            )? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn insert(
    connection: &Connection,
    store: i32,
    index: i32,
    primary_key: &[u8],
    keys: &[IndexedDBKeyType],
) -> Result<(), Error> {
    let mut stmt = connection.prepare_cached(
        "INSERT OR IGNORE INTO index_data (index_id, value, object_data_key, object_store_id) VALUES (?, ?, ?, ?)",
    )?;
    for key in keys {
        stmt.execute(params![index, encoding::serialize(key), primary_key, store])?;
    }
    Ok(())
}

/// Sustituye lo que los índices sabían de un registro que ya está guardado.
pub(super) fn write(
    connection: &Connection,
    store: i32,
    primary_key: &[u8],
    index_keys: &[(String, Vec<IndexedDBKeyType>)],
) -> Result<(), Error> {
    connection
        .prepare_cached("DELETE FROM index_data WHERE object_store_id = ? AND object_data_key = ?")?
        .execute(params![store, primary_key])?;
    for (name, keys) in index_keys {
        if let Some(index) = find(connection, store, name).optional()? {
            insert(connection, store, index.id, primary_key, keys)?;
        }
    }
    Ok(())
}

/// Olvida los registros de un rango, que van a borrarse.
pub(super) fn forget(
    connection: &Connection,
    store: i32,
    range: &IndexedDBKeyRange,
) -> Result<(), Error> {
    let mut sql = "DELETE FROM index_data WHERE object_store_id = ?".to_owned();
    let mut values = vec![Value::from(store)];
    within("object_data_key", range, &mut sql, &mut values);
    connection.execute(&sql, params_from_iter(values)).map(|_| ())
}

/// Devuelve el índice que se quiere consultar, ya completo.
pub(super) fn prepare(
    connection: &Connection,
    store: i32,
    source: &IndexSource,
) -> Result<i32, Error> {
    let index = find(connection, store, &source.name)?;
    let ready: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM index_ready WHERE index_id = ?)",
        [index.id],
        |row| row.get(0),
    )?;
    if ready {
        return Ok(index.id);
    }

    let mut last: Option<Vec<u8>> = None;
    loop {
        let batch = connection
            .prepare_cached(
                "SELECT key, data FROM object_data WHERE object_store_id = ? AND (?2 IS NULL OR key > ?2) ORDER BY key LIMIT ?3",
            )?
            .query_map(params![store, last, FILL_BATCH as i64], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<Vec<(Vec<u8>, Vec<u8>)>, Error>>()?;
        if batch.is_empty() {
            break;
        }
        let (primary_keys, records): (Vec<_>, Vec<_>) = batch.into_iter().unzip();
        let Some((reply, answer)) = generic_channel::channel() else {
            return Err(Error::InvalidQuery);
        };
        let fill = IndexFill {
            records,
            key_path: postcard::from_bytes(&index.key_path).map_err(|_| Error::InvalidQuery)?,
            multi_entry: index.multi_entry_index,
            reply,
        };
        // Si la página se cierra a medias, el índice queda pendiente para la próxima vez.
        if source.fill.send(fill).is_err() {
            return Err(Error::InvalidQuery);
        }
        let keys = answer.recv().map_err(|_| Error::InvalidQuery)?;
        for (primary_key, keys) in primary_keys.iter().zip(&keys) {
            insert(connection, store, index.id, primary_key, keys)?;
        }
        last = primary_keys.into_iter().next_back();
    }
    mark_ready(connection, index.id)?;
    Ok(index.id)
}

/// Completa un índice único recién creado y dice si los registros que ya había lo cumplen.
/// <https://www.w3.org/TR/IndexedDB-3/#dom-idbobjectstore-createindex>
pub(super) fn complete_unique(
    connection: &Connection,
    store: i32,
    source: &IndexSource,
) -> Result<bool, Error> {
    let index = prepare(connection, store, source)?;
    connection.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM index_data WHERE index_id = ? GROUP BY value HAVING COUNT(*) > 1)",
        [index],
        |row| row.get(0),
    )
}

/// Añade a la consulta que una columna esté dentro de un rango.
fn within(column: &str, range: &IndexedDBKeyRange, sql: &mut String, values: &mut Vec<Value>) {
    let mut bound = |key: &IndexedDBKeyType, operator: &str| {
        sql.push_str(&format!(" AND {column} {operator} ?"));
        values.push(Value::from(encoding::serialize(key)));
    };
    if let Some(key) = range.as_singleton() {
        return bound(key, "=");
    }
    if let Some(lower) = &range.lower {
        bound(lower, if range.lower_open { ">" } else { ">=" });
    }
    if let Some(upper) = &range.upper {
        bound(upper, if range.upper_open { "<" } else { "<=" });
    }
}

/// Los registros de un almacén, o de uno de sus índices, en orden creciente.
pub(super) fn rows(
    connection: &Connection,
    store: i32,
    index: Option<i32>,
    range: &IndexedDBKeyRange,
    step: &CursorStep,
) -> Result<Vec<Row>, Error> {
    let (table, owner, key, primary_key) = match index {
        Some(_) => ("index_data", "index_id", "value", "object_data_key"),
        None => ("object_data", "object_store_id", "key", "key"),
    };
    let (after, from, order) = if step.reverse {
        ("<", "<=", "DESC")
    } else {
        (">", ">=", "ASC")
    };

    let mut filter = format!("{owner} = ?");
    let mut values = vec![Value::from(index.unwrap_or(store))];
    within(key, range, &mut filter, &mut values);
    if let Some(start) = &step.from {
        filter.push_str(&format!(" AND {key} {from} ?"));
        values.push(Value::from(encoding::serialize(start)));
    }
    if let Some((position, primary_position)) = &step.after {
        values.push(Value::from(encoding::serialize(position)));
        if index.is_some() && !step.unique {
            filter.push_str(&format!(" AND ({key}, {primary_key}) {after} (?, ?)"));
            values.push(Value::from(encoding::serialize(primary_position)));
        } else {
            filter.push_str(&format!(" AND {key} {after} ?"));
        }
    }
    let limit = step.limit.map_or(String::new(), |limit| format!(" LIMIT {limit}"));

    let sql = match index {
        None => {
            let data = if step.key_only { "x''" } else { "data" };
            format!("SELECT key, key, {data} FROM {table} WHERE {filter} ORDER BY key {order}{limit}")
        },
        Some(_) => {
            // Sin repetir claves, de cada una interesa el primer registro, también hacia atrás.
            let (first, group) = if step.unique {
                (format!("MIN({primary_key})"), format!(" GROUP BY {key}"))
            } else {
                (primary_key.to_owned(), String::new())
            };
            let found = format!(
                "SELECT {key} AS k, {first} AS p FROM {table} WHERE {filter}{group} ORDER BY k {order}, p {order}{limit}"
            );
            if step.key_only {
                format!("SELECT k, p, x'' FROM ({found})")
            } else {
                values.push(Value::from(store));
                format!(
                    "SELECT r.k, r.p, d.data FROM ({found}) r CROSS JOIN object_data d \
                     ON d.object_store_id = ? AND d.key = r.p ORDER BY r.k {order}, r.p {order}"
                )
            }
        },
    };

    let mut found = connection
        .prepare(&sql)?
        .query_map(params_from_iter(values), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<Row>, Error>>()?;
    if step.reverse {
        found.reverse();
    }
    Ok(found)
}

pub(super) fn count(
    connection: &Connection,
    index: i32,
    range: &IndexedDBKeyRange,
) -> Result<u64, Error> {
    let mut sql = "SELECT COUNT(*) FROM index_data WHERE index_id = ?".to_owned();
    let mut values = vec![Value::from(index)];
    within("value", range, &mut sql, &mut values);
    connection
        .query_row(&sql, params_from_iter(values), |row| row.get::<_, i64>(0))
        .map(|count| count as u64)
}
