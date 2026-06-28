use crate::db::{self, get_db_path};
use std::path::Path;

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

pub fn cmd_mount() {
    println!("Mounting filesystem... (FUSE mount not yet implemented)");
}

pub fn cmd_unmount() {
    println!("Unmounting filesystem... (FUSE unmount not yet implemented)");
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
    println!("Suggesting tags for: {}", target);
    println!("(AI suggestions not yet implemented)");
    if Path::new(&target).is_dir() {
        println!("Would scan all files in directory and suggest tags for each.");
    } else {
        println!("Would analyze file and suggest appropriate tags.");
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

    let tag_names: Vec<&str> = tags_input.split(',').map(|s| s.trim()).collect();
    let mut created = Vec::new();
    let mut found = Vec::new();

    for tag_name in &tag_names {
        if tag_name.is_empty() {
            continue;
        }
        match db::create_tag(&conn, tag_name, "") {
            Ok(id) => {
                let exists = db::get_all_tags(&conn)
                    .map(|tags| tags.iter().any(|(_, n, _)| n == tag_name))
                    .unwrap_or(false);
                if exists {
                    created.push((id, tag_name.to_string()));
                } else {
                    created.push((id, tag_name.to_string()));
                }
            }
            Err(e) => {
                eprintln!("Error creating tag '{}': {}", tag_name, e);
            }
        }
    }

    for tag_name in &tag_names {
        if tag_name.is_empty() {
            continue;
        }
        if let Ok(tags) = db::get_all_tags(&conn) {
            if let Some((id, _, _)) = tags.iter().find(|(_, n, _)| n == tag_name) {
                if let Err(e) = db::tag_file(&conn, file_path, *id) {
                    eprintln!("Error tagging file: {}", e);
                } else {
                    found.push(tag_name.to_string());
                }
            }
        }
    }

    if !found.is_empty() {
        println!("Tagged '{}' with: {}", file_path, found.join(", "));
    }
    if !created.is_empty() {
        println!("Created new tag(s): {}", created.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", "));
    }
}

pub fn cmd_new_tag(name: &str, description: &str) {
    if name.is_empty() {
        eprintln!("Tag name cannot be empty.");
        std::process::exit(1);
    }

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    match db::create_tag(&conn, name, description) {
        Ok(id) => {
            println!("Created tag '{}' with id {} (description: {})", name, id, description);
        }
        Err(e) => {
            if e.to_string().contains("UNIQUE constraint failed") {
                eprintln!("Tag '{}' already exists.", name);
                std::process::exit(1);
            }
            eprintln!("Error creating tag: {}", e);
            std::process::exit(1);
        }
    }
}
