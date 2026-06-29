# Justfile for corten

# Build the project
build:
    cargo build

# Build with FUSE support
build-fuse:
    cargo build --features fuse

# Run tests
test:
    cargo test

# Check code
check:
    cargo check
    cargo clippy -- -D warnings 2>/dev/null || true

# Run the CLI
run *ARGS:
    cargo run -- {{ARGS}}

# Build release
release:
    cargo build --release --features fuse

# Format code
fmt:
    cargo fmt

# Clean build artifacts
clean:
    cargo clean