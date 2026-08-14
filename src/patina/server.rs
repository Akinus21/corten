//! Patina HTTP server: REST API + minimal web UI for Corten.
//!
//! Runs against the same real storage a server-side corten mount
//! uses. File content operations (upload/download/rename) touch real
//! bytes on disk directly. Tag operations (create/delete/rename tag/
//! edit description/move/copy) go through the same `db` module the
//! 9P server and MCP server already use -- per the design decision
//! that move/copy are "mostly just tag operations," with rename as
//! the one exception that touches the real file.

use axum::{
    extract::{Multipart, Path as AxumPath, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

use crate::db;

#[derive(Clone)]
struct AppState {
    storage_root: PathBuf,
}

/// Root directory for real file bytes uploaded through Patina.
/// Priority: CORTEN_STORAGE_ROOT env var (Docker deployment
/// convenience) > storage_root in config.toml (settings-UI-editable)
/// > default alongside the DB, matching the 9P server's managed
/// storage convention.
fn default_storage_root() -> PathBuf {
    if let Ok(root) = std::env::var("CORTEN_STORAGE_ROOT") {
        return PathBuf::from(root);
    }
    let config = crate::ai::config::load_patina_config();
    if !config.storage_root.is_empty() {
        return PathBuf::from(config.storage_root);
    }
    db::get_db_path()
        .parent()
        .map(|p| p.join("files"))
        .unwrap_or_else(|| PathBuf::from("./files"))
}

fn err_response(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn db_err(e: impl std::fmt::Display) -> Response {
    err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", e))
}

// ---- Tags ----

#[derive(Serialize)]
struct TagOut {
    id: i64,
    name: String,
    description: String,
}

async fn list_tags() -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    match db::get_all_tags(&conn) {
        Ok(tags) => Json(
            tags.into_iter()
                .map(|(id, name, description)| TagOut { id, name, description })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => db_err(e),
    }
}

#[derive(Deserialize)]
struct CreateTagIn {
    name: String,
    description: String,
}

async fn create_tag(Json(input): Json<CreateTagIn>) -> Response {
    if input.name.trim().is_empty() {
        return err_response(StatusCode::BAD_REQUEST, "Tag name cannot be empty");
    }
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    match db::create_tag(&conn, &input.name, &input.description) {
        Ok(id) => Json(TagOut {
            id,
            name: input.name,
            description: input.description,
        })
        .into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, format!("Create failed: {}", e)),
    }
}

#[derive(Deserialize)]
struct UpdateTagIn {
    name: String,
    description: String,
}

async fn update_tag(AxumPath(tag_id): AxumPath<i64>, Json(input): Json<UpdateTagIn>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    match db::update_tag(&conn, tag_id, &input.name, &input.description) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, format!("Update failed: {}", e)),
    }
}

async fn delete_tag(AxumPath(tag_id): AxumPath<i64>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    let tags = match db::get_all_tags(&conn) {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    let tag_name = match tags.iter().find(|(id, _, _)| *id == tag_id) {
        Some((_, name, _)) => name.clone(),
        None => return err_response(StatusCode::NOT_FOUND, "Tag not found"),
    };

    // Refuse to delete a tag that still has files or nested child
    // tags, matching the same standard rmdir-on-non-empty semantics
    // the 9P server's runlinkat uses.
    let has_files = db::get_all_file_tags(&conn)
        .map(|ft| ft.iter().any(|(_, _, tn, _)| tn == &tag_name))
        .unwrap_or(false);
    let has_children = tags
        .iter()
        .any(|(_, n, _)| n.starts_with(&format!("{}/", tag_name)));
    if has_files || has_children {
        return err_response(
            StatusCode::CONFLICT,
            "Tag still has files or nested tags; remove those first",
        );
    }

    match db::delete_tag(&conn, &tag_name) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, format!("Delete failed: {}", e)),
    }
}

// ---- Files ----

#[derive(Serialize)]
struct FileOut {
    file_path: String,
    name: String,
    size: u64,
    modified: Option<u64>,
    broken: bool,
}

async fn list_files_for_tag(AxumPath(tag_id): AxumPath<i64>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    let tags = match db::get_all_tags(&conn) {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    let tag_name = match tags.iter().find(|(id, _, _)| *id == tag_id) {
        Some((_, name, _)) => name.clone(),
        None => return err_response(StatusCode::NOT_FOUND, "Tag not found"),
    };

    let file_tags = match db::get_all_file_tags(&conn) {
        Ok(f) => f,
        Err(e) => return db_err(e),
    };

    let files: Vec<FileOut> = file_tags
        .into_iter()
        .filter(|(_, _, tn, _)| tn == &tag_name)
        .map(|(file_path, _, _, _)| {
            let meta = std::fs::metadata(&file_path).ok();
            let name = std::path::Path::new(&file_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| file_path.clone());
            FileOut {
                size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                modified: meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs()),
                broken: meta.is_none(),
                file_path,
                name,
            }
        })
        .collect();

    Json(files).into_response()
}

async fn upload_file(
    State(state): State<Arc<AppState>>,
    AxumPath(tag_id): AxumPath<i64>,
    mut multipart: Multipart,
) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    let tags = match db::get_all_tags(&conn) {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    if !tags.iter().any(|(id, _, _)| *id == tag_id) {
        return err_response(StatusCode::NOT_FOUND, "Tag not found");
    }

    let field = match multipart.next_field().await {
        Ok(Some(f)) => f,
        Ok(None) => return err_response(StatusCode::BAD_REQUEST, "No file provided"),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, format!("Upload error: {}", e)),
    };
    let file_name = match field.file_name() {
        Some(n) => n.to_string(),
        None => return err_response(StatusCode::BAD_REQUEST, "Missing filename"),
    };
    let data = match field.bytes().await {
        Ok(d) => d,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, format!("Upload error: {}", e)),
    };

    let dir = state.storage_root.join(tag_id.to_string());
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("Storage error: {}", e));
    }
    let target = dir.join(&file_name);
    if let Err(e) = std::fs::write(&target, &data) {
        return err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("Write failed: {}", e));
    }
    let target_str = target.to_string_lossy().to_string();
    if let Err(e) = db::tag_file(&conn, &target_str, tag_id) {
        return err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("Tag failed: {}", e));
    }

    Json(json!({ "ok": true, "file_path": target_str })).into_response()
}

#[derive(Deserialize)]
struct FilePathIn {
    file_path: String,
}

async fn download_file(Json(input): Json<FilePathIn>) -> Response {
    let path = std::path::Path::new(&input.file_path);
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(_) => return err_response(StatusCode::NOT_FOUND, "File not found on disk"),
    };
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "download".to_string());
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", file_name),
            ),
        ],
        data,
    )
        .into_response()
}

#[derive(Deserialize)]
struct MoveIn {
    file_path: String,
    from_tag_id: i64,
    to_tag_id: i64,
}

/// Move = untag from the old tag, tag with the new one. No physical
/// file movement -- a file's location on disk is independent of
/// which tag(s) it's filed under.
async fn move_file(Json(input): Json<MoveIn>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    let tags = match db::get_all_tags(&conn) {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    let from_name = tags.iter().find(|(id, _, _)| *id == input.from_tag_id).map(|(_, n, _)| n.clone());
    let (from_name, to_id_valid) = (
        from_name,
        tags.iter().any(|(id, _, _)| *id == input.to_tag_id),
    );
    if !to_id_valid {
        return err_response(StatusCode::NOT_FOUND, "Destination tag not found");
    }
    if let Some(from_name) = from_name {
        if let Err(e) = db::untag_file(&conn, &input.file_path, &from_name) {
            return err_response(StatusCode::BAD_REQUEST, format!("Untag failed: {}", e));
        }
    }
    match db::tag_file(&conn, &input.file_path, input.to_tag_id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, format!("Tag failed: {}", e)),
    }
}

#[derive(Deserialize)]
struct CopyIn {
    file_path: String,
    to_tag_id: i64,
}

/// Copy = tag the same file with an additional tag. One physical
/// file, appearing under multiple tags -- no duplication.
async fn copy_file(Json(input): Json<CopyIn>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    match db::tag_file(&conn, &input.file_path, input.to_tag_id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, format!("Tag failed: {}", e)),
    }
}

#[derive(Deserialize)]
struct RenameIn {
    file_path: String,
    new_name: String,
}

/// Rename is the one file operation that isn't purely a tag change:
/// since a file's displayed name is its real on-disk basename, this
/// physically renames the file and updates every file_tags row that
/// pointed at the old path (a file can carry multiple tags).
async fn rename_file(Json(input): Json<RenameIn>) -> Response {
    let old_path = std::path::Path::new(&input.file_path);
    let dir = match old_path.parent() {
        Some(d) => d,
        None => return err_response(StatusCode::BAD_REQUEST, "Invalid file path"),
    };
    let new_path = dir.join(&input.new_name);
    if std::fs::rename(old_path, &new_path).is_err() {
        return err_response(StatusCode::INTERNAL_SERVER_ERROR, "Rename failed on disk");
    }
    let new_path_str = new_path.to_string_lossy().to_string();

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    if let Err(e) = conn.execute(
        "UPDATE file_tags SET file_path = ?1 WHERE file_path = ?2",
        rusqlite::params![new_path_str, input.file_path],
    ) {
        return db_err(e);
    }

    if let Some(hash) = crate::db::hash::hash_file_content(&new_path) {
        let _ = crate::db::sync::log_event(
            &conn,
            "rename_file",
            &json!({ "content_hash": hash, "new_name": input.new_name }),
        );
    }

    Json(json!({ "ok": true, "file_path": new_path_str })).into_response()
}

async fn remove_from_tag(AxumPath(tag_id): AxumPath<i64>, Json(input): Json<FilePathIn>) -> Response {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => return db_err(e),
    };
    let tags = match db::get_all_tags(&conn) {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    let tag_name = match tags.iter().find(|(id, _, _)| *id == tag_id) {
        Some((_, name, _)) => name.clone(),
        None => return err_response(StatusCode::NOT_FOUND, "Tag not found"),
    };
    match db::untag_file(&conn, &input.file_path, &tag_name) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, format!("Untag failed: {}", e)),
    }
}

// ---- Settings ----

#[derive(Serialize)]
struct SettingsOut {
    port: u16,
    storage_root: String,
}

async fn get_settings() -> Response {
    let config = crate::ai::config::load_patina_config();
    Json(SettingsOut {
        port: config.port,
        storage_root: config.storage_root,
    })
    .into_response()
}

#[derive(Deserialize)]
struct SettingsIn {
    port: u16,
    storage_root: String,
}

/// Saves settings to config.toml. Note: a port change only takes
/// effect after Patina is restarted (`corten patina stop && corten
/// patina start`) -- this endpoint can't rebind its own listening
/// socket mid-flight, so the response says so explicitly rather than
/// implying it took effect immediately.
async fn put_settings(Json(input): Json<SettingsIn>) -> Response {
    let config = crate::ai::config::PatinaConfig {
        port: input.port,
        storage_root: input.storage_root,
    };
    match crate::ai::config::save_patina_config(&config) {
        Ok(()) => Json(json!({
            "ok": true,
            "note": "Saved. Restart Patina (corten patina stop && corten patina start) for a port change to take effect."
        }))
        .into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("Save failed: {}", e)),
    }
}

const INDEX_HTML: &str = include_str!("index.html");

async fn serve_index() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], INDEX_HTML)
}

pub async fn start_server(port: u16) {
    let state = Arc::new(AppState {
        storage_root: default_storage_root(),
    });
    let _ = std::fs::create_dir_all(&state.storage_root);

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(serve_index))
        .route("/api/tags", get(list_tags).post(create_tag))
        .route("/api/tags/:id", patch(update_tag).delete(delete_tag))
        .route("/api/tags/:id/files", get(list_files_for_tag))
        .route("/api/tags/:id/upload", post(upload_file))
        .route("/api/tags/:id/remove", post(remove_from_tag))
        .route("/api/files/download", post(download_file))
        .route("/api/files/move", post(move_file))
        .route("/api/files/copy", post(copy_file))
        .route("/api/files/rename", post(rename_file))
        .route("/api/settings", get(get_settings).put(put_settings))
        .layer(cors)
        .with_state(state)
        .merge(crate::beams::routes(default_storage_root()));

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("Patina listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
