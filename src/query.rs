use crate::db;

pub fn query_files(query: &str) -> Result<Vec<QueryResult>, String> {
    let conn = db::init_db().map_err(|e| e.to_string())?;

    let input_tags: Vec<String> = query
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    if input_tags.is_empty() {
        return Err("No tags provided for query. Usage: corten query <tags>".to_string());
    }

    let mut has_and = false;
    let mut has_or = false;
    let mut has_not = false;

    let mut and_tags: Vec<String> = Vec::new();
    let mut or_tags: Vec<String> = Vec::new();
    let mut not_tags: Vec<String> = Vec::new();

    for tag in &input_tags {
        if tag.starts_with("not:") || tag.starts_with('!') {
            let tag_name = tag.trim_start_matches("not:").trim_start_matches('!');
            if !tag_name.is_empty() {
                not_tags.push(tag_name.to_lowercase());
                has_not = true;
            }
        } else if tag.starts_with("or:") {
            let tag_name = tag.trim_start_matches("or:");
            if !tag_name.is_empty() {
                or_tags.push(tag_name.to_lowercase());
                has_or = true;
            }
        } else if tag.starts_with("and:") {
            let tag_name = tag.trim_start_matches("and:");
            if !tag_name.is_empty() {
                and_tags.push(tag_name.to_lowercase());
                has_and = true;
            }
        } else {
            and_tags.push(tag.to_lowercase());
        }
    }

    if !has_or && !has_not && and_tags.len() > 1 {
        has_and = true;
    }

    let all_results = db::get_all_file_tags(&conn).map_err(|e| e.to_string())?;

    let mut file_map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for (file_path, _tag_id, tag_name, _tag_desc) in all_results {
        file_map.entry(file_path).or_default().push(tag_name);
    }

    let mut results: Vec<QueryResult> = Vec::new();

    for (file_path, tags) in file_map {
        let file_tags_lower: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();

        if has_not {
            let has_any_not = not_tags.iter().any(|nt| file_tags_lower.contains(nt));
            if has_any_not {
                continue;
            }
        }

        if has_and && !and_tags.is_empty() {
            let has_all_and = and_tags.iter().all(|at| file_tags_lower.contains(at));
            if !has_all_and {
                continue;
            }
        } else if !and_tags.is_empty() {
            let has_all_and = and_tags.iter().all(|at| file_tags_lower.contains(at));
            if !has_all_and {
                continue;
            }
        }

        if has_or && !or_tags.is_empty() {
            let has_any_or = or_tags.iter().any(|ot| file_tags_lower.contains(ot));
            if !has_any_or {
                continue;
            }
        }

        if !has_and && !has_or && !has_not && and_tags.len() == 1 {
            if !file_tags_lower.contains(&and_tags[0]) {
                continue;
            }
        }

        results.push(QueryResult {
            file_path: file_path.clone(),
            tags: tags.clone(),
        });
    }

    results.sort_by(|a, b| a.file_path.cmp(&b.file_path));

    Ok(results)
}

pub fn query_untagged() -> Result<Vec<String>, String> {
    let conn = db::init_db().map_err(|e| e.to_string())?;

    let all_file_tags = db::get_all_file_tags(&conn).map_err(|e| e.to_string())?;

    let mut file_tag_count: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (file_path, _, _, _) in &all_file_tags {
        *file_tag_count.entry(file_path.clone()).or_insert(0) += 1;
    }

    let untagged: Vec<String> = file_tag_count
        .into_iter()
        .filter(|(_, count)| *count == 0)
        .map(|(fp, _)| fp)
        .collect();

    Ok(untagged)
}

pub fn query_stats() -> Result<TagStats, String> {
    let conn = db::init_db().map_err(|e| e.to_string())?;

    let tags = db::get_all_tags(&conn).map_err(|e| e.to_string())?;
    let file_tags = db::get_all_file_tags(&conn).map_err(|e| e.to_string())?;

    let mut tag_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (_, _, tag_name, _) in &file_tags {
        *tag_counts.entry(tag_name.clone()).or_insert(0) += 1;
    }

    let mut tag_stats: Vec<TagStatEntry> = tags
        .iter()
        .map(|(id, name, description)| TagStatEntry {
            id: *id,
            name: name.clone(),
            description: description.clone(),
            file_count: *tag_counts.get(name).unwrap_or(&0),
        })
        .collect();

    tag_stats.sort_by(|a, b| b.file_count.cmp(&a.file_count));

    let total_files = file_tags.iter().map(|(fp, _, _, _)| fp.clone()).collect::<std::collections::HashSet<_>>().len();
    let total_tags = tags.len();

    Ok(TagStats {
        total_files,
        total_tags,
        tag_stats,
    })
}

#[derive(Debug, Clone)]
pub struct QueryResult {
    pub file_path: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TagStatEntry {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub file_count: usize,
}

#[derive(Debug, Clone)]
pub struct TagStats {
    pub total_files: usize,
    pub total_tags: usize,
    pub tag_stats: Vec<TagStatEntry>,
}
