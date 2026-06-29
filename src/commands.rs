use crate::db::{self, get_db_path};
use crate::query;
use crate::suggest;
use std::path::Path;

#[cfg(feature = "fuse")]
use crate::fuse_fs;

pub fn cmd_init() {
    match db::init_db() {
        Ok(conn) => {
            let db_path = get_db_path();
            println!("Initialized corten database at {:?}", db_path);
            if let Ok(tags) = db::get_all_tags(&conn) {
                println!("Found {} existing tag(s).", tags.len());
            }
        }
        Err(e) => {
            eprintln!("Error initializing database: {}", e);
            std::process::exit(1);
        }
    }
}

pub fn cmd_tags() {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    match db::get_all_tags(&conn) {
        Ok(tags) => {
            if tags.is_empty() {
                println!("No tags found. Create one with: corten new-tag <name> <description>");
            } else {
                println!("Listing tags:");
                for (id, name, description) in tags {
                    println!("  [{}] {} - {}", id, name, description);
                }
            }
        }
        Err(e) => {
            eprintln!("Error fetching tags: {}", e);
            std::process::exit(1);
        }
    }
}

#[cfg(feature = "fuse")]
pub fn cmd_mount() {
    let mount_path = dirs::home_dir()
        .map(|h| h.join("Corten"))
        .unwrap_or_else(|| std::path::PathBuf::from("./Corten"))
        .to_string_lossy()
        .to_string();

    if std::path::Path::new(&mount_path).exists() {
        #[cfg(feature = "fuse")]
        {
            match fuse_fs::mount_filesystem(&mount_path) {
                Ok(()) => {
                    println!("Mounting filesystem at {}...", mount_path);
                }
                Err(e) => {
                    eprintln!("Error mounting filesystem: {}", e);
                    std::process::exit(1);
                }
            }
        }
        #[cfg(not(feature = "fuse"))]
        {
            eprintln!("FUSE support not enabled. Rebuild with --features fuse to enable mount/unmount.");
            std::process::exit(1);
        }
    } else {
        eprintln!("Mount point '{}' does not exist. Create it with: mkdir -p {}", mount_path, mount_path);
        std::process::exit(1);
    }
}

#[cfg(feature = "fuse")]
pub fn cmd_unmount() {
    #[cfg(feature = "fuse")]
    {
        match fuse_fs::unmount_filesystem() {
            Ok(()) => {
                println!("Unmounted filesystem.");
            }
            Err(e) => {
                eprintln!("Error unmounting filesystem: {}", e);
                std::process::exit(1);
            }
        }
    }
    #[cfg(not(feature = "fuse"))]
    {
        eprintln!("FUSE support not enabled. Rebuild with --features fuse to enable mount/unmount.");
        std::process::exit(1);
    }
}

pub fn cmd_daemon() {
    println!("Starting daemon... (filewatcher and AI recommendations not yet implemented)");
    println!("Daemon running. Press Ctrl+C to stop.");
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

pub fn cmd_suggest(path: Option<&str>) {
    let target = path.map(|p| p.to_string()).unwrap_or_else(|| ".".to_string());

    if Path::new(&target).is_dir() {
        suggest::suggest_for_directory(&target);
    } else {
        suggest::suggest_tags_for_path(&target);
    }
}

pub fn cmd_tag(file_path: &str, tags_input: &str) {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    let tag_names: Vec<String> = tags_input.split(',').map(|s| s.trim().to_lowercase()).collect();
    let mut tagged = Vec::new();
    let mut not_found = Vec::new();

    for tag_name in &tag_names {
        if tag_name.is_empty() {
            continue;
        }
        match db::get_all_tags(&conn) {
            Ok(tags) => {
                if let Some((id, _, _)) = tags.iter().find(|(_, n, _)| n == tag_name) {
                    if let Err(e) = db::tag_file(&conn, file_path, *id) {
                        eprintln!("Error tagging file: {}", e);
                    } else {
                        tagged.push(tag_name.clone());
                    }
                } else {
                    not_found.push(tag_name.clone());
                }
            }
            Err(e) => {
                eprintln!("Error fetching tags: {}", e);
            }
        }
    }

    if !not_found.is_empty() {
        eprintln!("Tag(s) not found: {}. Create them first with: corten new-tag <name> <description>", not_found.join(", "));
        std::process::exit(1);
    }

    if !tagged.is_empty() {
        println!("Tagged '{}' with: {}", file_path, tagged.join(", "));
    }
}

pub fn cmd_new_tag(name: &str, description: &str) {
    let name_lower = name.to_lowercase();

    if name_lower.is_empty() {
        eprintln!("Tag name cannot be empty.");
        std::process::exit(1);
    }

    if description.is_empty() {
        eprintln!("Tag description cannot be empty. Usage: corten new-tag <name> <description>");
        std::process::exit(1);
    }

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    match db::create_tag(&conn, &name_lower, description) {
        Ok(id) => {
            println!("Created tag '{}' with id {} (description: {})", name_lower, id, description);
        }
        Err(e) => {
            if e.to_string().contains("UNIQUE constraint failed") {
                eprintln!("Tag '{}' already exists.", name_lower);
                std::process::exit(1);
            }
            eprintln!("Error creating tag: {}", e);
            std::process::exit(1);
        }
    }
}

pub fn cmd_edit_tag(name_or_id: &str, new_name: &str, description: &str) {
    if name_or_id.is_empty() {
        eprintln!("Nothing to update. Provide tag name and/or description.");
        eprintln!("Usage: corten edit-tag <name> [new_name] [description]");
        std::process::exit(1);
    }

    if new_name.is_empty() && description.is_empty() {
        eprintln!("Nothing to update. Provide new name and/or description.");
        eprintln!("Usage: corten edit-tag <name> [new_name] [description]");
        std::process::exit(1);
    }

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    let existing = match db::get_tag_by_name(&conn, name_or_id) {
        Ok(Some(t)) => t,
        Ok(None) => {
            eprintln!("Tag '{}' not found.", name_or_id);
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("Error fetching tag: {}", e);
            std::process::exit(1);
        }
    };

    let new_tag_name = if new_name.is_empty() { existing.1.as_str() } else { &new_name.to_lowercase() };
    let new_desc = if description.is_empty() { existing.2.as_str() } else { description };

    match db::update_tag(&conn, existing.0, new_tag_name, new_desc) {
        Ok(()) => {
            println!("Updated tag '{}': '{}' - {}", existing.1, new_tag_name, new_desc);
        }
        Err(e) => {
            if e.to_string().contains("UNIQUE constraint failed") {
                eprintln!("Tag name '{}' already exists.", new_name);
                std::process::exit(1);
            }
            eprintln!("Error updating tag: {}", e);
            std::process::exit(1);
        }
    }
}

pub fn cmd_query(query_str: &str) {
    if query_str.is_empty() {
        eprintln!("Usage: corten query <tags>");
        eprintln!("  Query files by tags. Tags are comma-separated.");
        eprintln!("  Operators:");
        eprintln!("    tag1,tag2      - Files with ALL tags (AND)");
        eprintln!("    or:tag1,tag2   - Files with ANY tag (OR)");
        eprintln!("    not:tag1       - Files WITHOUT this tag (NOT)");
        eprintln!("  Examples:");
        eprintln!("    corten query work,important");
        eprintln!("    corten query or:work,personal");
        eprintln!("    corten query work,not:archive");
        std::process::exit(1);
    }

    match query::query_files(query_str) {
        Ok(results) => {
            if results.is_empty() {
                println!("No files found matching query: {}", query_str);
            } else {
                println!("Found {} file(s):", results.len());
                for result in &results {
                    println!("  {} [{}]", result.file_path, result.tags.join(", "));
                }
            }
        }
        Err(e) => {
            eprintln!("Error executing query: {}", e);
            std::process::exit(1);
        }
    }
}

pub fn cmd_untagged() {
    match query::query_untagged() {
        Ok(files) => {
            if files.is_empty() {
                println!("No tagged files found.");
            } else {
                println!("Found {} file(s) with no tags:", files.len());
                for file in &files {
                    println!("  {}", file);
                }
            }
        }
        Err(e) => {
            eprintln!("Error fetching untagged files: {}", e);
            std::process::exit(1);
        }
    }
}

pub fn cmd_stats() {
    match query::query_stats() {
        Ok(stats) => {
            println!("Corten Statistics:");
            println!("  Total unique files: {}", stats.total_files);
            println!("  Total tags: {}", stats.total_tags);
            println!();
            println!("Tag usage:");
            if stats.tag_stats.is_empty() {
                println!("  (no tags)");
            } else {
                for stat in &stats.tag_stats {
                    println!("  [{}] {} - {} ({} file(s))", stat.id, stat.name, stat.description, stat.file_count);
                }
            }
        }
        Err(e) => {
            eprintln!("Error fetching statistics: {}", e);
            std::process::exit(1);
        }
    }
}
