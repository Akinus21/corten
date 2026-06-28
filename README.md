# Corten

A Rust-based file tagging system with FUSE filesystem support and AI-powered auto-tagging.

## Status

Early development. The full implementation is being built out issue-by-issue via the AI-assisted pipeline.

## Features

- **FUSE filesystem** — mount a directory and tag files via filesystem operations
- **Taxonomy engine** — hierarchical tag taxonomy with conflict resolution
- **AI auto-tagging** — automatically suggest and apply tags based on file content
- **Database** — SQLite-backed tag store with full-text search
- **Ingest modules** — support for office documents, media files, and more

## Installation

### Homebrew (Linux)

```bash
brew tap akinus/forgejo https://forge.akinus21.com/akinus/homebrew-akinus21-forge.git
brew install corten
```

### From Source

```bash
cargo build --release
./target/release/corten --help
```

## Usage

```bash
# Mount a directory as a tagged filesystem
corten mount /path/to/library /path/to/mount

# Tag a file
corten tag myfile.txt --add "important,readme"

# List tags
corten tags

# Search by tag
corten search --tag important
```

## Development

```bash
cargo build --release
cargo test
cargo fmt
cargo clippy -- -D warnings
```
