//! Patina: web UI and REST API for Corten, meant to run on the Beams
//! server against the same real storage the server-side corten mount
//! uses. File operations (upload/download/rename) touch real bytes
//! on disk directly; tag operations (create/delete/move/copy/edit
//! description) go straight through the same `db` module the 9P
//! server and MCP server already use.

pub mod server;
