//! MCP HTTP server implementation.
//!
//! Runs an axum HTTP server that accepts JSON-RPC requests over POST /rpc.
//! Handles tool calls by delegating to functions in the tools module.

use axum::{
    extract::Json,
    routing::post,
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::SocketAddr;
use tower_http::cors::{Any, CorsLayer};

use crate::mcp::tools;

/// JSON-RPC request structure.
#[derive(Debug, Deserialize)]
pub struct JsonRpcRequest {
    jsonrpc: String,
    pub id: Value,
    pub method: String,
    pub params: Option<Value>,
}

/// JSON-RPC response structure.
#[derive(Debug, Serialize)]
pub struct JsonRpcResponse {
    jsonrpc: String,
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
pub struct JsonRpcError {
    code: i32,
    message: String,
    data: Option<Value>,
}

impl JsonRpcResponse {
    fn success(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    fn error(id: Value, code: i32, message: &str) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.to_string(),
                data: None,
            }),
        }
    }
}

/// Handle incoming JSON-RPC requests.
async fn handle_rpc(Json(request): Json<JsonRpcRequest>) -> Json<JsonRpcResponse> {
    // Validate JSON-RPC version
    if request.jsonrpc != "2.0" {
        return Json(JsonRpcResponse::error(
            request.id,
            -32600,
            "Invalid JSON-RPC version",
        ));
    }

    // Parse parameters
    let params = request.params.unwrap_or(Value::Null);

    // Route to appropriate tool
    let result = route_method(&request.method, params);

    match result {
        Ok(value) => Json(JsonRpcResponse::success(request.id, value)),
        Err(e) => Json(JsonRpcResponse::error(request.id, -32603, &e)),
    }
}

/// Route method call to appropriate tool and execute it.
fn route_method(method: &str, params: Value) -> Result<Value, String> {
    match method {
        "corten_tag_file" => {
            let file_path = params
                .get("file_path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing or invalid 'file_path' parameter".to_string())?;
            let tags = params
                .get("tags")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing or invalid 'tags' parameter".to_string())?;
            tools::tag_file(file_path, tags).map(|r| serde_json::to_value(r).unwrap_or_default())
        }
        "corten_query_files" => {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing or invalid 'query' parameter".to_string())?;
            tools::query_files(query).map(|r| serde_json::to_value(r).unwrap_or_default())
        }
        "corten_list_tags" => {
            tools::list_tags().map(|r| serde_json::to_value(r).unwrap_or_default())
        }
        "corten_suggest" => {
            let file_path = params
                .get("file_path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing or invalid 'file_path' parameter".to_string())?;
            tools::suggest(file_path).map(|r| serde_json::to_value(r).unwrap_or_default())
        }
        "corten_add_tag" => {
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing or invalid 'name' parameter".to_string())?;
            let description = params
                .get("description")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing or invalid 'description' parameter".to_string())?;
            tools::add_tag(name, description).map(|r| serde_json::to_value(r).unwrap_or_default())
        }
        "corten_get_tags" => {
            let file_path = params
                .get("file_path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing or invalid 'file_path' parameter".to_string())?;
            tools::get_tags(file_path).map(|r| serde_json::to_value(r).unwrap_or_default())
        }
        _ => Err(format!("Unknown method: {}", method)),
    }
}

/// Start the MCP HTTP server on the specified port.
pub async fn start_server(port: u16) {
    // Configure CORS for MCP clients
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/rpc", post(handle_rpc))
        .layer(cors);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("MCP server listening on http://{}", addr);
    println!("POST JSON-RPC requests to http://{}/rpc", addr);

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}