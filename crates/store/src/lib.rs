//! Reads the tables the collectors write, from DynamoDB, from a SQLite file or from
//! a fixture, and writes them.

mod dynamo;
mod fixture;
mod last;
mod load;
mod query;
mod sqlite;
mod write;

pub use dynamo::Dynamo;
pub use fixture::{Fixture, FixtureError};
pub use query::{Query, ReadError, Table};
pub use sqlite::Sqlite;
pub use write::{WriteError, expires_in_days};

use serde_json::Value;

pub enum Store {
    Dynamo(Dynamo),
    Sqlite(Sqlite),
    Fixture(Fixture),
}

impl Store {
    async fn items(&self, query: &Query) -> Result<Vec<Value>, ReadError> {
        match self {
            Self::Dynamo(dynamo) => dynamo.items(query).await,
            Self::Sqlite(sqlite) => sqlite.items(query),
            Self::Fixture(fixture) => Ok(fixture.items(query)),
        }
    }

    /// Replaces the item with the same key, if there is one.
    pub async fn put(
        &self,
        table: Table,
        item: &Value,
        expires: Option<i64>,
    ) -> Result<(), WriteError> {
        match self {
            Self::Dynamo(dynamo) => dynamo.put(table, item, expires).await,
            Self::Sqlite(sqlite) => sqlite.put(table, item, expires),
            Self::Fixture(_) => Err(WriteError::ReadOnly),
        }
    }
}
