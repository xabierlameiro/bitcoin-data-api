use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use rusqlite::{Connection, params};
use serde_json::Value;

use crate::query::{Query, Range, ReadError, Table};
use crate::write::WriteError;

/// One table for all of them, with the keys DynamoDB has.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS items (
        name TEXT NOT NULL,
        partition TEXT NOT NULL,
        sort TEXT NOT NULL,
        body TEXT NOT NULL,
        expires INTEGER,
        PRIMARY KEY (name, partition, sort)
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS items_by_expiry ON items (expires) WHERE expires IS NOT NULL;
";
/// The collector and the API have the file open at once.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

/// A file on this machine. A query takes milliseconds, so it does not leave the
/// thread it is asked on.
pub struct Sqlite(Mutex<Connection>);

impl Sqlite {
    /// Creates the file if it is not there.
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        Self::with(Connection::open(path)?)
    }

    fn with(connection: Connection) -> Result<Self, rusqlite::Error> {
        connection.busy_timeout(LONGEST_WAIT)?;
        // Lets the API read while the collector writes.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self(Mutex::new(connection)))
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn items(&self, query: &Query) -> Result<Vec<Value>, ReadError> {
        self.select(query)
            .map_err(|error| ReadError::Query(error.to_string()))?
            .iter()
            .map(|body| serde_json::from_str(body).map_err(|_| ReadError::Shape("body")))
            .collect()
    }

    fn select(&self, query: &Query) -> Result<Vec<String>, rusqlite::Error> {
        let (since, order, limit) = match &query.range {
            Range::Since(since) => (since.as_str(), "ASC", -1),
            Range::Newest(count) => ("", "DESC", i64::try_from(*count).unwrap_or(-1)),
        };
        let connection = self.connection();
        let mut statement = connection.prepare_cached(&format!(
            "SELECT body FROM items
             WHERE name = ?1 AND partition = ?2 AND sort >= ?3
             ORDER BY sort {order} LIMIT ?4"
        ))?;
        let values = params![query.table.layout().0, query.partition, since, limit];
        let mut bodies = statement
            .query_map(values, |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        if matches!(query.range, Range::Newest(_)) {
            bodies.reverse();
        }
        Ok(bodies)
    }

    /// Also takes out what has expired, which DynamoDB does by itself.
    pub(crate) fn put(
        &self,
        table: Table,
        item: &Value,
        expires: Option<i64>,
    ) -> Result<(), WriteError> {
        let (name, partition_key, sort_key) = table.layout();
        let key = |name| item[name].as_str().ok_or(WriteError::Key(name));
        let values = params![
            name,
            key(partition_key)?,
            key(sort_key)?,
            item.to_string(),
            expires
        ];
        let connection = self.connection();
        connection
            .execute(
                "INSERT OR REPLACE INTO items (name, partition, sort, body, expires)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                values,
            )
            .and_then(|_| {
                let now = Timestamp::now().as_second();
                connection.execute("DELETE FROM items WHERE expires < ?1", [now])
            })
            .map(drop)
            .map_err(|error| WriteError::Put(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Sqlite {
        Sqlite::with(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn bar(date: &str, close: f64) -> Value {
        serde_json::json!({"symbol": "BTCUSD", "date": date, "close": close})
    }

    fn closes(store: &Sqlite, range: Range) -> Vec<f64> {
        let query = Query {
            table: Table::DailyBars,
            partition: "BTCUSD",
            range,
            fields: &[],
        };
        let items = store.items(&query).unwrap();
        items
            .iter()
            .map(|item| item["close"].as_f64().unwrap())
            .collect()
    }

    #[test]
    fn items_come_oldest_first_and_the_last_write_stays() {
        let store = store();
        for (date, close) in [
            ("2026-12-21", 3.0),
            ("2026-12-19", 1.0),
            ("2026-12-20", 9.0),
            ("2026-12-20", 0.1),
        ] {
            store
                .put(Table::DailyBars, &bar(date, close), None)
                .unwrap();
        }
        assert_eq!(closes(&store, Range::Newest(2)), [0.1, 3.0]);
        assert_eq!(closes(&store, Range::Newest(9)), [1.0, 0.1, 3.0]);
        let since = Range::Since("2026-12-20".to_owned());
        assert_eq!(closes(&store, since), [0.1, 3.0]);
    }

    #[test]
    fn what_has_expired_goes_with_the_next_write() {
        let store = store();
        let later = Timestamp::now().as_second() + 60;
        for (date, expires) in [
            ("2026-12-19", Some(1)),
            ("2026-12-20", Some(later)),
            ("2026-12-21", None),
        ] {
            store
                .put(Table::DailyBars, &bar(date, 1.0), expires)
                .unwrap();
        }
        assert_eq!(closes(&store, Range::Newest(9)).len(), 2);
    }

    #[test]
    fn an_item_without_its_key_is_refused() {
        let item = serde_json::json!({"symbol": "BTCUSD"});
        let result = store().put(Table::DailyBars, &item, None);
        assert!(matches!(result, Err(WriteError::Key("date"))));
    }
}
