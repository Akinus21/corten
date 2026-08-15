//! Beams: the client<->server sync protocol built on top of the
//! db::sync change journal.
//!
//! Protocol, in two phases:
//! 1. Push: caller sends its unsynced events. Receiver applies each
//!    one. Any tag_file event for content the receiver doesn't have
//!    yet comes back in the response's `needs` list rather than
//!    failing the whole batch.
//! 2. If `needs` is non-empty, the caller uploads those blobs (it
//!    has them locally, since it's the one that created the file)
//!    via the blob endpoint, then re-pushes the same events -- now
//!    idempotent no-ops except the ones that can finally apply.
//!
//! Pull is the mirror: caller asks for events since some id it
//! hasn't seen, applies them locally, downloading any blobs it needs
//! from the peer.
//!
//! Storage for content fetched this way lands in the same managed
//! storage / dedup-relocation path the 9P server already uses, via
//! CORTEN_STORAGE_ROOT, so a synced file behaves identically to one
//! created locally.

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

use crate::db;
use crate::db::sync::{ApplyResult, SyncEvent};

pub mod auth;
pub mod client;

pub struct BeamsState {
    pub storage_root: std::path::PathBuf,
}

#[derive(Deserialize)]
struct PushIn {
    events: Vec<IncomingEvent>,
}

#[derive(Deserialize)]
struct IncomingEvent {
    device_id: String,
    operation: String,
    payload: serde_json::Value,
}

#[derive(Serialize)]
struct PushOut {
    applied: usize,
    needs: Vec<NeedEntry>,
}

#[derive(Serialize)]
struct NeedEntry {
    content_hash: String,
    file_name: String,
}

async fn push(State(state): State<Arc<BeamsState>>, Json(input): Json<PushIn>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", e)),
    };

    let mut applied = 0usize;
    let mut needs: Vec<NeedEntry> = Vec::new();

    for e in &input.events {
        // Reconstruct a SyncEvent for apply_event. The incoming id/
        // timestamp aren't meaningful locally -- what matters is the
        // operation, payload, and originating device_id (so a THIRD
        // device that later syncs with us can still trace back who
        // made the change, and so we don't re-apply our own events
        // pushed back at us).
        let event = SyncEvent {
            id: 0,
            device_id: e.device_id.clone(),
            operation: e.operation.clone(),
            payload: e.payload.clone(),
            timestamp: 0,
        };
        match db::sync::apply_event(&conn, &event) {
            ApplyResult::Applied => applied += 1,
            ApplyResult::NeedsContent { content_hash, file_name } => {
                // The client may have already uploaded this exact
                // content via upload_blob on a prior attempt in the
                // same sync run -- that endpoint only writes bytes to
                // the staging area, it doesn't create a file_tags row
                // (it has no tag context). Check the staging path
                // directly before asking for another upload.
                let staged_path = state.storage_root.join("_synced").join(&file_name);
                let staged_matches = db::hash::hash_file_content(&staged_path).as_deref()
                    == Some(content_hash.as_str());

                if staged_matches {
                    let tag_name = event.payload.get("tag_name").and_then(|v| v.as_str());
                    let tagged = tag_name.and_then(|tn| {
                        let tombstoned_after = db::tags::get_tombstone_by_name(&conn, tn)
                            .ok()
                            .flatten()
                            .map(|deleted_at| deleted_at > event.timestamp)
                            .unwrap_or(false);
                        if tombstoned_after {
                            return None;
                        }
                        let tag_id = db::tags::get_or_create_tag_raw(&conn, tn, "").ok()?;
                        let path_str = staged_path.to_string_lossy().to_string();
                        db::files::tag_file_raw(&conn, &path_str, tag_id, Some(event.timestamp)).ok().map(|_| ())
                    });
                    if tagged.is_some() {
                        applied += 1;
                        continue;
                    }
                }

                needs.push(NeedEntry { content_hash, file_name });
            }
            ApplyResult::Skipped => {}
        }
    }

    Json(PushOut { applied, needs }).into_response()
}

#[derive(Deserialize)]
struct PullQuery {
    since: i64,
    device_id: String,
}

#[derive(Serialize)]
struct PullOut {
    events: Vec<SyncEvent>,
    latest_id: i64,
}

async fn pull(Query(q): Query<PullQuery>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", e)),
    };
    let events = match db::get_events_since(&conn, q.since, &q.device_id) {
        Ok(e) => e,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", e)),
    };
    let latest_id = db::latest_event_id(&conn).unwrap_or(q.since);
    Json(PullOut { events, latest_id }).into_response()
}

async fn download_blob(State(state): State<Arc<BeamsState>>, AxumPath(hash): AxumPath<String>) -> Response {
    let _ = &state; // reserved for future use (e.g. auth-scoped storage roots)
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", e)),
    };
    let path = match db::files::find_file_by_content_hash(&conn, &hash) {
        Ok(Some(p)) => p,
        Ok(None) => return err(StatusCode::NOT_FOUND, "No local file with that content hash"),
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", e)),
    };
    match std::fs::read(&path) {
        Ok(data) => (
            [(header::CONTENT_TYPE, "application/octet-stream")],
            data,
        )
            .into_response(),
        Err(_) => err(StatusCode::NOT_FOUND, "File missing on disk"),
    }
}

#[derive(Deserialize)]
struct UploadQuery {
    file_name: String,
}

/// Accept an uploaded blob for a content hash the pushing peer
/// mentioned in a `needs` response. Stored under the same "staging"
/// area the 9P server uses (CORTEN_STORAGE_ROOT/files/_synced/), left
/// there permanently rather than deduped/relocated -- unlike the 9P
/// server's own staging, there's no tag context here yet to relocate
/// intelligently by, since the actual tag_file event gets applied on
/// the caller's retry push, not this upload itself.
async fn upload_blob(
    State(state): State<Arc<BeamsState>>,
    AxumPath(hash): AxumPath<String>,
    Query(q): Query<UploadQuery>,
    body: axum::body::Bytes,
) -> Response {
    let dir = state.storage_root.join("_synced");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("Storage error: {}", e));
    }
    let target = dir.join(&q.file_name);
    if let Err(e) = std::fs::write(&target, &body) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("Write failed: {}", e));
    }

    // Sanity check: what we received should actually hash to what
    // was requested. If not, something's wrong (corruption, wrong
    // file) -- don't leave a mismatched file lying around claiming
    // to be this hash.
    match db::hash::hash_file_content(&target) {
        Some(actual) if actual == hash => {
            Json(json!({ "ok": true, "file_path": target.to_string_lossy() })).into_response()
        }
        _ => {
            let _ = std::fs::remove_file(&target);
            err(StatusCode::BAD_REQUEST, "Uploaded content hash mismatch")
        }
    }
}

fn err(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

/// Requires a valid Authelia-issued Bearer token (correct signature,
/// not expired, right issuer/audience, corten-sync scope) on every
/// /beams/* request. Config is loaded fresh per-request (cheap file
/// read) rather than threaded through as state, keeping this simple.
async fn require_auth(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<Response, Response> {
    let config = crate::ai::config::load_beams_config();
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));

    let Some(token) = token else {
        return Err(err(StatusCode::UNAUTHORIZED, "Missing Authorization: Bearer token"));
    };

    match auth::verify_token(token, &config.authelia_issuer, &config.audience).await {
        Ok(()) => Ok(next.run(req).await),
        Err(e) => Err(err(StatusCode::UNAUTHORIZED, e)),
    }
}

/// Beams routes, meant to be merged into Patina's router (same
/// process, same port -- see patina::server::start_server).
///
/// Protected by Authelia JWT verification (see require_auth above) --
/// every request needs a valid Bearer token with the corten-sync
/// scope. Still worth keeping this port akai-net/WireGuard-only
/// rather than fully public, as defense in depth.
pub fn routes(storage_root: std::path::PathBuf) -> Router {
    let state = Arc::new(BeamsState { storage_root });
    Router::new()
        .route("/beams/push", post(push))
        .route("/beams/pull", get(pull))
        .route("/beams/blob/:hash", get(download_blob).post(upload_blob))
        .route_layer(axum::middleware::from_fn(require_auth))
        // axum's default request body limit is 2MB, easily exceeded by
        // a push batch with many events or a blob upload for a real
        // file. 1GB is generous without being fully unbounded.
        .layer(axum::extract::DefaultBodyLimit::max(1024 * 1024 * 1024))
        .with_state(state)
}
