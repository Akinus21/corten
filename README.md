# Corten

A Rust-based file tagging system with FUSE virtual filesystem, semantic tag taxonomy, and built-in AI auto-tagging.

<!-- re-trigger CI -->

## Quick Start

```bash
# Install
cargo build --release
./target/release/corten init

# Tag a file
corten tag myfile.txt --add "important,readme"

# Search by tags
corten files --tag "important AND NOT readme"
```

## CLI Commands

| Command | Description |
|---------|-------------|
| `corten init` | Initialize the database and configuration |
| `corten tag <file> --add <tags>` | Add tags to a file |
| `corten tag <file> --remove <tags>` | Remove tags from a file |
| `corten tags` | List all tags in the database |
| `corten files --tag <query>` | List files matching a tag query |
| `corten suggest <file>` | Get AI tag suggestions for a file |
| `corten mount <dir> <mountpoint>` | Mount FUSE filesystem |
| `corten daemon` | Run the MCP server |
| `corten mcp` | Run as MCP server for AI tools |

## Boolean Query Syntax

The `--tag` option supports Boolean queries:

| Example | Meaning |
|---------|---------|
| `important` | Files tagged "important" |
| `important AND readme` | Files with both tags |
| `important OR readme` | Files with either tag |
| `important AND NOT readme` | "important" but not "readme" |
| `"work documents"` | Exact phrase match |

## FUSE Mounting

Mount a directory as a tagged filesystem:

```bash
corten mount /path/to/library /path/to/mount
```

In the mounted view, files appear with `.tag` extensions (e.g., `report.pdf.tag`). The tags are stored in extended attributes. The FUSE mount requires the `fuse` feature to be enabled at build time:

```bash
cargo build --features fuse
```

## Configuration

Configuration is stored at `~/.config/corten/config.toml`:

```toml
[database]
path = "~/.local/share/corten/tags.db"

[ai]
provider = "openai"  # or "anthropic"
model = "gpt-4o"
api_key = ""         # set your API key

[fuse]
mount_point = "~/.corten/mount"
```

## Installation

### Homebrew (Linux)

```bash
brew tap akinus/forgejo https://forge.akinus21.com/akinus/homebrew-akinus21-forge.git
brew install corten
```

### From Source

```bash
cargo build --release --features fuse
./target/release/corten --help
```

## License

MIT# trigger

trigger level2
