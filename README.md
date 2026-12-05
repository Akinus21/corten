# Corten

A Rust-based file tagging system. Tag files, query them with boolean expressions,
and browse the tag tree through a 9P virtual filesystem.

## Quick Start

```bash
# Install
cargo build --release --features ninep

# Initialize the database (run once)
./target/release/corten init

# Tag a file
corten tag myfile.txt work,important

# Search by tags (boolean queries)
corten files "work and not archived"
```

## CLI Commands

| Command | Description |
|---------|-------------|
| `corten init` | Initialize the database and configuration |
| `corten tag <file> <tags>` | Add comma-separated tags to a file (e.g. `corten tag a.txt work,important`) |
| `corten tags` | List all tags in the database |
| `corten files "<query>"` | List files matching a boolean tag expression |
| `corten new-tag <name> <description>` | Create a new tag with a description |
| `corten edit-tag <name> [new_name] [description]` | Edit a tag's name and/or description |
| `corten suggest [path]` | Get AI tag suggestions for a file or directory |
| `corten mount [mountpoint]` | Mount the 9P filesystem (default: `/mnt/corten`) |
| `corten mount --foreground` | Run the 9P server in the foreground (root only; useful for debugging) |
| `corten unmount [mountpoint]` | Unmount the 9P filesystem |
| `corten daemon` | Run the file watcher daemon (auto-tag new files) |
| `corten mcp [port]` | Run the MCP server for AI tools (default: 3456) |

## Boolean Query Syntax

The `corten files` command supports boolean tag queries:

| Example | Meaning |
|---------|---------|
| `important` | Files tagged "important" |
| `important AND readme` | Files with both tags |
| `important OR readme` | Files with either tag |
| `important AND NOT readme` | "important" but not "readme" |
| `(work OR personal) AND important` | Grouped with parentheses |
| `school` | Hierarchical: matches `school`, `school/art`, anything under `school/...` |

## 9P Mounting

The 9P mount exposes your tag tree as a virtual filesystem. Each top-level
tag becomes a directory; the files inside are the files bearing that tag.
Hierarchical tags (e.g. `school/art`) appear as nested directories.

```bash
corten init              # initialize the database
corten mount             # mounts at /mnt/corten by default
corten mount ~/my-tags   # or anywhere you can write to
corten unmount           # tears it down
```

`corten mount` needs root for the kernel mount, and it handles that
itself: run it as your regular user and it re-execs through `sudo`
(you'll get one password prompt). Do **not** run `sudo corten mount`
yourself — with a Homebrew install, `sudo`'s `secure_path` does not
include Homebrew's bin directory, so sudo cannot find the `corten`
binary at all ("sudo: corten: command not found"). If you ever must
invoke it under sudo directly, use the full path:
`sudo "$(which corten)" mount`.

### Requirements

- Linux with the **9P kernel module** loaded:
  ```bash
  sudo modprobe 9p 9pnet            # for 9P over TCP (trans=tcp, used here)
  sudo modprobe 9pnet_virtio        # additionally, for virtio-9p transports
  ```
  Check with `lsmod | grep 9p`. If `modprobe 9p` fails, your kernel was built
  without 9P support and you'll need a different kernel (or a kernel module
  package like `linux-modules-extra-$(uname -r)` on Debian/Ubuntu).
- `sudo` (the mount runs as root).
- `mount` from util-linux.
- Build the binary with `--features ninep` (the default `corten` Homebrew
  bottle already includes it).

### Troubleshooting

- **"Mount failed." with empty stderr** - the 9P kernel module isn't loaded.
  Run `sudo modprobe 9p 9pnet` and retry.
- **"Failed to re-exec corten via sudo"** - `sudo` is not installed. Install it
  or run `corten mount` directly as root.
- **"Port 9564 is already in use"** - some other process is bound to the
  9P server port. Stop it or change `NINEP_PORT` (compile-time constant).

## Configuration

Configuration is stored at `~/.config/corten/config.toml` and is created with
sane defaults on first run:

```toml
[ollama]
base_url = "http://ollama.akinus21.com"
model = "minimax-m2.7:cloud"

[watcher]
enabled = true
watch_dirs = ["~/Documents", "~/Downloads"]
auto_tag_threshold = 0.85

[mount]
mount_point = "/mnt/corten"
```

## Installation

### Homebrew (Linux)

```bash
brew tap akinus21/tap
brew install akinus21/tap/corten
```

### From Source

```bash
cargo build --release --features ninep
./target/release/corten init
```

## License

MIT
