//! The whole document of each fixture, next to it. A change in one of them is
//! either meant or a mistake, and the diff says which. To write them again:
//!
//! `UPDATE_DOCUMENTS=1 cargo test -p api --test documents`

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use serde_json::Value;

async fn compare(name: &str) {
    let path = common::fixture(&format!("{name}.document.json"));
    let document = common::snapshot(&format!("{name}.json")).await;
    if std::env::var_os("UPDATE_DOCUMENTS").is_some() {
        let text = serde_json::to_string_pretty(&document).unwrap();
        std::fs::write(&path, text + "\n").unwrap();
    }
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for (section, expected) in expected.as_object().unwrap() {
        assert_eq!(&document[section], expected, "{name}: {section}");
    }
}

#[tokio::test]
async fn a_full_day() {
    compare("full").await;
}

#[tokio::test]
async fn a_day_with_gaps() {
    compare("gaps").await;
}
