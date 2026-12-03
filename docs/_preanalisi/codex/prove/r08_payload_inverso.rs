//! Counts logical key and value bytes for the hub in a closed synthetic vault.
use fjall::{Database, KeyspaceCreateOptions};
use std::{env, error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let path = env::args().nth(1).ok_or("missing fixture path")?;
    let target: u64 = env::args().nth(2).ok_or("missing hub UID")?.parse()?;
    if !Path::new(&path).is_dir() {
        return Err("fixture not found".into());
    }
    let db = Database::builder(path).open()?;
    if !db.keyspace_exists("ks_post_rev") {
        return Err("fixture has no reverse posting list".into());
    }
    let space = db.keyspace("ks_post_rev", KeyspaceCreateOptions::default)?;
    let mut keys = 0_u64;
    let mut key_bytes = 0_u64;
    let mut value_bytes = 0_u64;
    let mut prefix = None;
    for row in space.iter() {
        let (key, value) = row.into_inner()?;
        if key.len() != 28 || key[..8] != 0_u64.to_be_bytes() || key[12..20] != target.to_be_bytes() {
            return Err("unexpected key outside the only fixture hub".into());
        }
        let current = &key[..20];
        if prefix.get_or_insert_with(|| current.to_vec()).as_slice() != current {
            return Err("more than one posting series".into());
        }
        keys += 1;
        key_bytes += key.len() as u64;
        value_bytes += value.len() as u64;
    }
    println!("{keys} {key_bytes} {value_bytes}");
    Ok(())
}
