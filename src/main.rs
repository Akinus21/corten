// Corten - Rust-based file tagging system with FUSE + AI auto-tagging.

use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("");

    match cmd {
        "--help" | "-h" | "help" | "" => {
            println!("corten 0.0.1");
            println!("Usage: corten <command>");
            println!("Commands:");
            println!("  help     Show this help message");
            println!("  tags     List all tags");
            println!("  mount    Mount the tagged filesystem");
        }
        "tags" => {
            println!("Listing tags...");
        }
        "mount" => {
            println!("Mounting filesystem...");
        }
        _ => {
            println!("corten: unknown command '{}'. See 'corten help'.", cmd);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_string_is_nonempty() {
        assert!(!env!("CARGO_PKG_VERSION").is_empty());
    }

    #[test]
    fn package_name_is_corten() {
        assert_eq!(env!("CARGO_PKG_NAME"), "corten");
    }
}