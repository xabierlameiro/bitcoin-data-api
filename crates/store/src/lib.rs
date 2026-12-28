//! Reads the tables the collectors write, from DynamoDB or from a fixture file,
//! and writes them.

mod dynamo;
mod fixture;
mod load;
mod query;
mod write;

pub use dynamo::Dynamo;
pub use fixture::{Fixture, FixtureError};
pub use query::{Query, ReadError, Table};
pub use write::{WriteError, expires_in_days};

use serde_json::Value;

pub enum Store {
    Dynamo(Dynamo),
    Fixture(Fixture),
}

impl Store {
    async fn items(&self, query: &Query) -> Result<Vec<Value>, ReadError> {
        match self {
            Self::Dynamo(dynamo) => dynamo.items(query).await,
            Self::Fixture(fixture) => Ok(fixture.items(query)),
        }
    }
}
