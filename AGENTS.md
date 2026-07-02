# Developer Instructions

## Building Locally

### Using Distrobox
```bash
distrobox enter devops
cargo build --release
```

### Direct Build
```bash
cargo build --release
```

Binary location: `target/release/corten`

## Testing FUSE Mount

```bash
# Unmount if already mounted
fusermount -zu /tmp/corten 2>/dev/null || true
rm -rf /tmp/corten

# Create mount point and run
mkdir -p /tmp/corten
./target/release/corten /tmp/corten &
sleep 2

# Test
ls -la /tmp/corten
ls -la /tmp/corten/school 2>/dev/null

# Cleanup
fusermount -zu /tmp/corten
pkill -f corten
```

## CI/CD

- CI runs on push/PR via GitHub Actions
- Devops distrobox is used for builds
- Tests run against the var/home/gabriel/Projects/corten codebase

## Database

- SQLite database at `~/.corten/corten.db`
- Run `corten init` to reset
