//! Prints the JSON Schema of `GET /v1/snapshot`:
//! `cargo run --example schema > schema/snapshot.v1.json`

fn main() -> Result<(), serde_json::Error> {
    println!("{}", api::snapshot_schema()?);
    Ok(())
}
