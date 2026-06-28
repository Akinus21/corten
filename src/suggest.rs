use crate::db;
use std::path::Path;

pub fn suggest_tags_for_path(target: &str) {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            return;
        }
    };

    let existing_tags = match db::get_all_tags(&conn) {
        Ok(tags) => tags,
        Err(e) => {
            eprintln!("Error fetching tags: {}", e);
            return;
        }
    };

    if existing_tags.is_empty() {
        println!("No tags exist yet. Create some tags first with: corten new-tag <name> <description>");
        return;
    }

    let path = Path::new(target);
    let target_name = path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| target.to_lowercase());

    let suggestions = analyze_and_suggest(&target_name, &existing_tags);

    if suggestions.is_empty() {
        println!("No suggestions for '{}'. Existing tags: {}", target, existing_tags.iter().map(|(_, n, _)| n.as_str()).collect::<Vec<_>>().join(", "));
    } else {
        println!("Suggested tags for '{}':", target);
        for (tag_name, confidence) in &suggestions {
            println!("  {} ({:.0}% confidence)", tag_name, confidence * 100.0);
        }
    }
}

fn analyze_and_suggest(target_name: &str, tags: &[(i64, String, String)]) -> Vec<(String, f32)> {
    let mut suggestions = Vec::new();
    let target_lower = target_name.to_lowercase();

    let keywords: &[(&str, &[&str])] = &[
        ("school", &["school", "learn", "education", "course", "book", "tutorial", "study"]),
        ("work", &["work", "office", "project", "client", "meeting", "report", "presentation"]),
        ("personal", &["personal", "private", " diary", "note", "journal"]),
        ("photo", &["photo", "image", "picture", "camera", "gallery", "photo"]),
        ("video", &["video", "movie", "clip", "film", "watch"]),
        ("music", &["music", "song", "audio", "mp3", "playlist"]),
        ("document", &["doc", "pdf", "txt", "note", "letter"]),
        ("code", &["code", "src", "git", "repository", "programming", "script"]),
        ("download", &["download", "downloads"]),
        ("archive", &["zip", "tar", "gz", "rar", "archive", "compressed"]),
    ];

    for (_, tag_name, description) in tags {
        let tag_lower = tag_name.to_lowercase();
        let desc_lower = description.to_lowercase();

        let mut confidence: f32 = 0.0;

        for (keyword, related) in keywords {
            if tag_lower.contains(keyword) || desc_lower.contains(keyword) {
                confidence += 0.3;
            }
            for rel in *related {
                if target_lower.contains(rel) {
                    confidence += 0.2;
                }
            }
        }

        if target_lower.contains(&tag_lower) {
            confidence += 0.5;
        }

        if confidence > 0.1 {
            suggestions.push((tag_name.clone(), confidence.min(1.0)));
        }
    }

    suggestions.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    suggestions.truncate(5);
    suggestions
}

pub fn suggest_for_directory(dir_path: &str) {
    let path = Path::new(dir_path);
    if !path.is_dir() {
        eprintln!("'{}' is not a directory.", dir_path);
        return;
    }

    println!("Scanning directory: {}", dir_path);

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            return;
        }
    };

    let existing_tags = match db::get_all_tags(&conn) {
        Ok(tags) => tags,
        Err(e) => {
            eprintln!("Error fetching tags: {}", e);
            return;
        }
    };

    if existing_tags.is_empty() {
        println!("No tags exist yet. Create some tags first with: corten new-tag <name> <description>");
        return;
    }

    let entries = match std::fs::read_dir(path) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("Error reading directory: {}", e);
            return;
        }
    };

    let mut file_count = 0;
    for entry in entries.flatten() {
        let file_path = entry.path();
        if file_path.is_file() {
            file_count += 1;
            let file_name = file_path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();

            let suggestions = analyze_and_suggest(&file_name, &existing_tags);
            if !suggestions.is_empty() {
                println!("\n{}:", file_name);
                for (tag_name, confidence) in &suggestions {
                    println!("  {} ({:.0}%)", tag_name, confidence * 100.0);
                }
            }
        }
    }

    if file_count == 0 {
        println!("No files found in directory.");
    } else {
        println!("\nScanned {} file(s).", file_count);
    }
}