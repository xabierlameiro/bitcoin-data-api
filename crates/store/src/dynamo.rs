use std::collections::HashMap;

use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::error::DisplayErrorContext;
use aws_sdk_dynamodb::types::AttributeValue;
use serde_json::Value;

use crate::query::{Query, Range, ReadError, Table};

#[derive(Clone)]
pub struct Dynamo {
    pub(crate) client: Client,
    table_prefix: String,
}

impl Dynamo {
    pub fn new(config: &aws_config::SdkConfig, table_prefix: String) -> Self {
        Self {
            client: Client::new(config),
            table_prefix,
        }
    }

    pub(crate) fn table_name(&self, table: Table) -> String {
        format!("{}-{}", self.table_prefix, table.layout().0)
    }

    pub(crate) async fn items(&self, query: &Query) -> Result<Vec<Value>, ReadError> {
        let (_, partition_key, sort_key) = query.table.layout();
        let mut condition = "#pk = :pk".to_owned();
        // Every name goes through an alias: several are reserved words.
        let mut names = HashMap::from([("#pk".to_owned(), partition_key.to_owned())]);
        let mut values = HashMap::from([(
            ":pk".to_owned(),
            AttributeValue::S(query.partition.to_owned()),
        )]);
        if let Range::Since(since) = &query.range {
            condition.push_str(" AND #sk >= :since");
            names.insert("#sk".to_owned(), sort_key.to_owned());
            values.insert(":since".to_owned(), AttributeValue::S(since.clone()));
        }
        let wanted = match query.range {
            Range::Newest(count) => Some(count),
            Range::Since(_) => None,
        };

        let mut request = self
            .client
            .query()
            .table_name(self.table_name(query.table))
            .key_condition_expression(condition)
            .scan_index_forward(wanted.is_none())
            .set_limit(wanted.and_then(|count| i32::try_from(count).ok()))
            .set_expression_attribute_values(Some(values));
        if !query.fields.is_empty() {
            let (projection, aliases) = projection(query.fields);
            names.extend(aliases);
            request = request.projection_expression(projection);
        }

        // A query stops at 1 MB, long before the end of three months of hourly
        // items, and says nothing about it except by handing over a key.
        let mut pages = request
            .set_expression_attribute_names(Some(names))
            .into_paginator()
            .send();
        let mut items: Vec<Value> = Vec::new();
        while let Some(page) = pages.next().await {
            let page =
                page.map_err(|error| ReadError::Query(DisplayErrorContext(&error).to_string()))?;
            items.extend(serde_dynamo::from_items::<_, Value>(
                page.items.unwrap_or_default(),
            )?);
            if wanted.is_some_and(|count| items.len() >= count) {
                break;
            }
        }
        if let Some(count) = wanted {
            items.truncate(count);
            items.reverse();
        }
        Ok(items)
    }
}

fn projection(fields: &[&str]) -> (String, HashMap<String, String>) {
    let mut aliases = HashMap::new();
    let paths: Vec<String> = fields
        .iter()
        .map(|field| {
            let segments: Vec<String> = field
                .split('.')
                .map(|name| {
                    let alias = format!("#{name}");
                    aliases.insert(alias.clone(), name.to_owned());
                    alias
                })
                .collect();
            segments.join(".")
        })
        .collect();
    (paths.join(", "), aliases)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_paths_get_one_alias_per_name() {
        let (expression, aliases) = projection(&["m2.date", "m2.value"]);
        assert_eq!(expression, "#m2.#date, #m2.#value");
        assert_eq!(aliases.len(), 3);
        assert_eq!(aliases["#value"], "value");
    }
}
