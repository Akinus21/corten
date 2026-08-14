//! Client-side of Beams sync: `corten beams sync` talks to a peer's
//! /beams/push, /beams/pull, and /beams/blob endpoints.
//!
//! Push: send our own unsynced events; if the peer reports it needs
//! content for any of them, upload those blobs (we have them, since
//! we're the one who created the file) and re-push so the events
//! that needed content now apply.
//!
//! Pull: fetch the peer's events we haven't seen, apply them
//! locally; if applying needs content we don't have, download it
//! from the peer and re-apply.
//!
//! Authenticated via a fresh Authelia client_credentials token
//! fetched at the start of each sync run (see beams::auth) -- no
//! token caching needed since this is a short-lived CLI invocation,
//! not a long-running daemon.

use crate::db;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize)]
struct OutgoingEvent {
    device_id: String,
    operation: String,
    payload: serde_json::Value,
}

#[derive(Deserialize)]
struct PushResponse {
    #[allow(dead_code)]
    applied: usize,
    needs: Vec<NeedEntry>,
}

#[derive(Deserialize)]
struct NeedEntry {
    content_hash: String,
    #[allow(dead_code)]
    file_name: String,
}

#[derive(Deserialize)]
struct PullResponse {
    events: Vec<db::SyncEvent>,
    latest_id: i64,
}

pub async fn sync(peer_url: &str) -> Result<String, String> {
    let peer_url = peer_url.trim_end_matches('/');
    let client = reqwest::Client::new();
    let conn = db::init_db().map_err(|e| format!("DB error: {}", e))?;
    let device_id = db::get_or_create_device_id(&conn).map_err(|e| format!("DB error: {}", e))?;

    // Clean up orphaned tag references before syncing -- repairs what
    // can be found (by content hash or unambiguous filename match),
    // removes what can't. Best-effort: an fsck failure shouldn't
    // block the actual sync from proceeding.
    if let Ok(report) = crate::db::fsck::run(&conn) {
        if !report.repaired.is_empty() || !report.removed.is_empty() {
            crate::logging::info(&format!(
                "fsck before sync: {} repaired, {} removed",
                report.repaired.len(),
                report.removed.len()
            ));
        }
    }

    let beams_config = crate::ai::config::load_beams_config();
    if beams_config.authelia_issuer.is_empty() || beams_config.client_id.is_empty() {
        return Err(
            "Beams auth not configured: set authelia_issuer, client_id, client_secret, and audience under [beams] in ~/.config/corten/config.toml"
                .to_string(),
        );
    }
    let token = crate::beams::auth::get_client_token(
        &beams_config.authelia_issuer,
        &beams_config.client_id,
        &beams_config.client_secret,
        &beams_config.audience,
    )
    .await?;

    let (pushed, uploaded) = push(&client, peer_url, &token, &conn, &device_id).await?;
    let pulled = pull(&client, peer_url, &token, &conn, &device_id).await?;

    Ok(format!(
        "Synced with {}: pushed {} event(s) ({} blob(s) uploaded), pulled {} event(s).",
        peer_url, pushed, uploaded, pulled
    ))
}

async fn push(
    client: &reqwest::Client,
    peer_url: &str,
    token: &str,
    conn: &rusqlite::Connection,
    device_id: &str,
) -> Result<(usize, usize), String> {
    let since = db::get_cursor(conn, "beams_pushed_cursor");
    let events = db::get_own_events_since(conn, since, device_id).map_err(|e| format!("DB error: {}", e))?;
    if events.is_empty() {
        return Ok((0, 0));
    }

    let outgoing: Vec<OutgoingEvent> = events
        .iter()
        .map(|e| OutgoingEvent {
            device_id: e.device_id.clone(),
            operation: e.operation.clone(),
            payload: e.payload.clone(),
        })
        .collect();
    let max_id = events.iter().map(|e| e.id).max().unwrap_or(since);

    let resp = client
        .post(format!("{}/beams/push", peer_url))
        .bearer_auth(token)
        .json(&json!({ "events": outgoing }))
        .send()
        .await
        .map_err(|e| format!("Push request failed: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Push failed: HTTP {} - {}", status, body));
    }
    let result: PushResponse = resp
        .json()
        .await
        .map_err(|e| format!("Push response parse failed: {}", e))?;

    let mut uploaded = 0;
    if !result.needs.is_empty() {
        for need in &result.needs {
            if let Ok(Some(local_path)) = db::files::find_file_by_content_hash(conn, &need.content_hash) {
                let data = match std::fs::read(&local_path) {
                    Ok(d) => d,
                    Err(e) => {
                        // File was tagged before but is missing/moved
                        // now -- skip just this one rather than
                        // failing the whole sync over a single stale
                        // reference. Other events in the same batch
                        // should still get their chance.
                        eprintln!("Skipping upload for {} (unreadable: {})", local_path, e);
                        continue;
                    }
                };
                let file_name = std::path::Path::new(&local_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let upload_result = client
                    .post(format!("{}/beams/blob/{}", peer_url, need.content_hash))
                    .bearer_auth(token)
                    .query(&[("file_name", file_name)])
                    .body(data)
                    .send()
                    .await;
                match upload_result {
                    Ok(_) => uploaded += 1,
                    Err(e) => eprintln!("Blob upload failed for {}: {}", local_path, e),
                }
            }
        }
        // Re-push the same batch now that the peer has the content
        // it was missing -- idempotent for events that already
        // applied, and should now succeed for the ones that needed it.
        client
            .post(format!("{}/beams/push", peer_url))
            .bearer_auth(token)
            .json(&json!({ "events": outgoing }))
            .send()
            .await
            .map_err(|e| format!("Re-push failed: {}", e))?;
    }

    db::set_cursor(conn, "beams_pushed_cursor", max_id).map_err(|e| format!("DB error: {}", e))?;
    Ok((events.len(), uploaded))
}

async fn pull(
    client: &reqwest::Client,
    peer_url: &str,
    token: &str,
    conn: &rusqlite::Connection,
    device_id: &str,
) -> Result<usize, String> {
    let since = db::get_cursor(conn, "beams_pulled_cursor");
    let resp = client
        .get(format!("{}/beams/pull", peer_url))
        .bearer_auth(token)
        .query(&[("since", since.to_string()), ("device_id", device_id.to_string())])
        .send()
        .await
        .map_err(|e| format!("Pull request failed: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Pull failed: HTTP {} - {}", status, body));
    }
    let result: PullResponse = resp
        .json()
        .await
        .map_err(|e| format!("Pull response parse failed: {}", e))?;

    let mut applied = 0;
    for event in &result.events {
        match db::apply_event(conn, event) {
            db::ApplyResult::Applied => applied += 1,
            db::ApplyResult::NeedsContent { content_hash, file_name } => {
                if download_and_save(client, peer_url, token, &content_hash, &file_name)
                    .await
                    .is_ok()
                {
                    // Now that we have the content locally, applying
                    // again should succeed (tag_file resolves it via
                    // find_file_by_content_hash).
                    if let db::ApplyResult::Applied = db::apply_event(conn, event) {
                        applied += 1;
                    }
                }
            }
            db::ApplyResult::Skipped => {}
        }
    }

    db::set_cursor(conn, "beams_pulled_cursor", result.latest_id).map_err(|e| format!("DB error: {}", e))?;
    Ok(applied)
}

async fn download_and_save(
    client: &reqwest::Client,
    peer_url: &str,
    token: &str,
    content_hash: &str,
    file_name: &str,
) -> Result<(), String> {
    let resp = client
        .get(format!("{}/beams/blob/{}", peer_url, content_hash))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("Blob download failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Blob download failed: HTTP {}", resp.status()));
    }
    let data = resp.bytes().await.map_err(|e| format!("Blob read failed: {}", e))?;

    // Same staging convention the 9P server and beams upload endpoint
    // use, so a synced-in file behaves the same as one created any
    // other way.
    let root = if let Ok(r) = std::env::var("CORTEN_STORAGE_ROOT") {
        std::path::PathBuf::from(r)
    } else {
        crate::ai::config::get_real_home_dir().join(".local/share/corten/files")
    };
    let dir = root.join("_synced");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Storage error: {}", e))?;
    let target = dir.join(file_name);
    std::fs::write(&target, &data).map_err(|e| format!("Write failed: {}", e))?;

    // Verify what we got actually matches -- don't leave a
    // mismatched file lying around claiming to be this hash.
    match db::hash::hash_file_content(&target) {
        Some(actual) if actual == content_hash => Ok(()),
        _ => {
            let _ = std::fs::remove_file(&target);
            Err("Downloaded content hash mismatch".to_string())
        }
    }
}
