mod ai;
mod commands;
mod db;
mod ingest;
mod models;
mod mcp;
mod suggest;
mod watcher;

#[cfg(feature = "fuse")]
mod fuse_fs;

use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("");

    match cmd {
        "--help" | "-h" | "help" | "" => {
            println!("corten 0.0.1");
            println!("Usage: corten <command>");
            println!("Commands:");
            println!("  help         Show this help message");
            println!("  init         Initialize the corten database");
            println!("  tags         List all tags");
            #[cfg(feature = "fuse")]
            println!("  mount        Mount the tagged filesystem");
            #[cfg(not(feature = "fuse"))]
            println!("  mount        Mount the tagged filesystem (requires --features fuse)");
            #[cfg(feature = "fuse")]
            println!("  unmount      Unmount the tagged filesystem");
            #[cfg(not(feature = "fuse"))]
            println!("  unmount      Unmount the tagged filesystem (requires --features fuse)");
            println!("  daemon       Start the daemon (filewatcher, AI recommendations)");
            println!("  suggest      Prompt corten for label suggestions");
            println!("               Usage: corten suggest [path]");
            println!("  tag          Tag a file with given tags");
            println!("               Usage: corten tag <file> <tags>");
            println!("  new-tag      Create a new tag with description");
            println!("               Usage: corten new-tag <name> <description>");
            println!("  edit-tag     Edit an existing tag's name and/or description");
            println!("               Usage: corten edit-tag <name> [new_name] [description]");
            println!("  files        Query files by boolean tag expression");
            println!("               Usage: corten files \"<query>\"");
            println!("               Query operators: and, or, not");
            println!("               Examples: corten files \"work and important\"");
            println!("                         corten files \"work or personal\"");
            println!("                         corten files \"work and not archived\"");
            println!("  mcp          Start the MCP server for external integrations");
            println!("               Usage: corten mcp [port] (default: 3456)");
        }
        "init" => {
            commands::cmd_init();
        }
        "tags" => {
            commands::cmd_tags();
        }
        #[cfg(feature = "fuse")]
        "mount" => {
            commands::cmd_mount();
        }
        #[cfg(not(feature = "fuse"))]
        "mount" => {
            eprintln!("FUSE support not enabled. Rebuild with --features fuse to enable mount/unmount.");
            std::process::exit(1);
        }
        #[cfg(feature = "fuse")]
        "unmount" => {
            commands::cmd_unmount();
        }
        #[cfg(not(feature = "fuse"))]
        "unmount" => {
            eprintln!("FUSE support not enabled. Rebuild with --features fuse to enable mount/unmount.");
            std::process::exit(1);
        }
        "daemon" => {
            commands::cmd_daemon();
        }
        "suggest" => {
            let path = args.get(2).map(|s| s.as_str());
            commands::cmd_suggest(path);
        }
        "tag" => {
            let file_path = args.get(2).map(|s| s.as_str());
            let tags = args.get(3).map(|s| s.as_str());
            match (file_path, tags) {
                (Some(fp), Some(t)) => {
                    commands::cmd_tag(fp, t);
                }
                _ => {
                    eprintln!("Usage: corten tag <file> <tags>");
                    std::process::exit(1);
                }
            }
        }
        "new-tag" => {
            let name = args.get(2).map(|s| s.as_str());
            let description = args.get(3).map(|s| s.as_str()).unwrap_or("");
            match name {
                Some(n) => {
                    commands::cmd_new_tag(n, description);
                }
                _ => {
                    eprintln!("Usage: corten new-tag <name> <description>");
                    std::process::exit(1);
                }
            }
        }
        "edit-tag" => {
            let name_or_id = args.get(2).map(|s| s.as_str());
            let new_name = args.get(3).map(|s| s.as_str()).unwrap_or("");
            let description = args.get(4).map(|s| s.as_str()).unwrap_or("");
            match name_or_id {
                Some(n) => {
                    commands::cmd_edit_tag(n, new_name, description);
                }
                _ => {
                    eprintln!("Usage: corten edit-tag <name> [new_name] [description]");
                    std::process::exit(1);
                }
            }
        }
        "files" => {
            let query = args.get(2).map(|s| s.as_str());
            match query {
                Some(q) => {
                    commands::cmd_files(q);
                }
                _ => {
                    eprintln!("Usage: corten files \"<query>\"");
                    eprintln!("Query operators: and, or, not");
                    eprintln!("Examples: corten files \"work and important\"");
                    eprintln!("          corten files \"work or personal\"");
                    eprintln!("          corten files \"work and not archived\"");
                    std::process::exit(1);
                }
            }
        }
        "mcp" => {
            let port = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3456);
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(commands::cmd_mcp(port));
        }
        _ => {
            println!("corten: unknown command '{}'. See 'corten help'.", cmd);
        }
    }
}
