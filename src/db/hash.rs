//! Shared content hashing, used to identify "the same file" across
//! devices for Beams sync (a file lives at a different real path on
//! each machine, so path can't be the identity -- content can).
//!
//! Not cryptographic -- this is content-addressed dedup/identity at
//! personal-library scale, so a fast std-only hash (no new crate
//! dependency) is enough. Duplicated from the equivalent function in
//! ninep_server.rs rather than shared, since that module is gated
//! behind the `ninep` feature and this needs to be usable without it
//! (Patina and MCP tools don't require the ninep feature).

use std::io::Read;

pub fn hash_file_content(path: &std::path::Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    use std::hash::Hasher;
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.write(&buf[..n]);
    }
    Some(format!("{:x}", hasher.finish()))
}
