use crate::db::{self, get_db_path};

use std::path::PathBuf;
use std::ffi::CStr;
use std::path::Path;

#[cfg(feature = "ninep")]
use crate::ninep_server;

pub const NINEP_PORT: u16 = 9564;

fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

fn get_user_home(username: &str) -> Option<PathBuf> {
    unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let mut buf: Vec<u8> = vec![0; 8192];

        let mut user_with_nul = username.as_bytes().to_vec();
        user_with_nul.push(0);

        let ret = libc::getpwnam_r(
            user_with_nul.as_ptr() as *const libc::c_char,
            &mut pwd,
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            &mut result,
        );

        if ret == 0 && !result.is_null() {
            let dir = (*result).pw_dir;
            if !dir.is_null() {
                return Some(PathBuf::from(CStr::from_ptr(dir).to_string_lossy().into_owned()));
            }
        }
    }
    None
}

/// Look up a username's numeric UID, needed to build `XDG_RUNTIME_DIR`
/// / `DBUS_SESSION_BUS_ADDRESS` explicitly for `systemd-run --user`,
/// since a bare `sudo -u` does not reliably forward those.
fn get_user_uid(username: &str) -> Option<u32> {
    unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let mut buf: Vec<u8> = vec![0; 8192];

        let mut user_with_nul = username.as_bytes().to_vec();
        user_with_nul.push(0);

        let ret = libc::getpwnam_r(
            user_with_nul.as_ptr() as *const libc::c_char,
            &mut pwd,
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            &mut result,
        );

        if ret == 0 && !result.is_null() {
            return Some((*result).pw_uid);
        }
    }
    None
}

fn get_pid_file() -> std::path::PathBuf {
    db::get_db_path().parent().unwrap_or(&std::path::PathBuf::from(".")).join("corten.pid")
}

pub fn is_server_running() -> bool {
    let pid_file = get_pid_file();
    
    #[cfg(unix)]
    {
        if let Ok(pid_str) = std::fs::read_to_string(&pid_file) {
            if let Ok(pid) = pid_str.trim().parse::<u32>() {
                if unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 {
                    use std::net::TcpListener;
                    if TcpListener::bind(("127.0.0.1", NINEP_PORT)).is_ok() {
                        return false;
                    }
                    return true;
                }
                let _ = std::fs::remove_file(&pid_file);
            }
        }
    }
    
    false
}

pub fn port_listeners_process_name() -> Option<String> {
    #[cfg(unix)]
    {
        use std::process::Command;
        let output = Command::new("lsof")
            .args(["-i", &format!(":{}", NINEP_PORT)])
            .output()
            .ok()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines().skip(1) {
            let cmd = line.split_whitespace().next()?;
            if !cmd.is_empty() {
                return Some(cmd.to_string());
            }
        }
    }
    None
}

fn write_pid_file() -> std::io::Result<()> {
    let pid_file = get_pid_file();
    if let Some(parent) = pid_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&pid_file, std::process::id().to_string())
}

fn cleanup_pid_file() {
    let _ = std::fs::remove_file(get_pid_file());
}

pub fn cmd_init() {
    let is_root = unsafe { libc::geteuid() == 0 };
    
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
    
    if is_root {
        if let Err(e) = setup_corten_group() {
            eprintln!("Warning: could not set up corten group: {}", e);
        }
    } else {
        println!("Note: Run with sudo once to set up corten group for passwordless mount.");
    }

    if !is_server_running() {
        println!("Starting 9P server on port {}...", NINEP_PORT);
        start_ninep_server_bg();
    } else {
        println!("9P server already running.");
    }
}

fn setup_corten_group() -> std::io::Result<()> {
    let sudo_user = std::env::var("SUDO_USER").map_err(|_| std::io::Error::new(std::io::ErrorKind::Other, "SUDO_USER not set"))?;
    let exe = std::env::current_exe()?;
    
    std::process::Command::new("groupadd")
        .arg("-f")
        .arg("corten")
        .output()?;
    
    std::process::Command::new("gpasswd")
        .arg("-a")
        .arg(&sudo_user)
        .arg("corten")
        .output()?;
    
    std::fs::create_dir_all("/etc/sudoers.d")?;
    
    let sudoers_content = format!("%corten ALL=(ALL) NOPASSWD: {}\n", exe.to_string_lossy());
    std::fs::write("/etc/sudoers.d/corten", &sudoers_content)?;
    std::process::Command::new("chmod")
        .arg("0440")
        .arg("/etc/sudoers.d/corten")
        .output()?;
    
    std::process::Command::new("setcap")
        .arg("cap_net_bind_service=+ep")
        .arg(&exe)
        .output()?;
    
    println!("Added {} to corten group. Log out and back in for group changes to take effect.", sudo_user);
    println!("Set up capabilities for privileged port binding.");
    Ok(())
}

fn update_sudoers(exe: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all("/etc/sudoers.d")?;
    let sudoers_content = format!("%corten ALL=(ALL) NOPASSWD: {}\n", exe.to_string_lossy());
    std::fs::write("/etc/sudoers.d/corten", &sudoers_content)?;
    std::process::Command::new("chmod")
        .arg("0440")
        .arg("/etc/sudoers.d/corten")
        .output()?;
    Ok(())
}

pub fn start_ninep_server_bg() {
    cleanup_pid_file();

    let exe = std::env::current_exe().unwrap();

    if is_root() {
        if let Err(e) = update_sudoers(&exe) {
            eprintln!("Warning: could not update sudoers: {}", e);
        }
    }

    std::thread::sleep(std::time::Duration::from_millis(500));

    // Compute the log path once and pass it to the 9P server child so
    // that all 9P protocol trace output goes to the same file the user
    // reads with `corten logs`. We pass it as a CLI arg (--log) rather
    // than an env var because `sudo` filters most environment
    // variables when running a command as a different user, so the
    // env var wouldn't reach the 9P server child reliably.
    let ninep_log = crate::logging::log_path();
    let ninep_log_str = ninep_log.to_string_lossy().to_string();

    // Launch via `systemd-run --user --scope` (as the target user) so
    // the server lives in a transient scope owned by that user's
    // persistent systemd --user manager, not in the calling login
    // session's own scope. Plain `setsid` only detaches from the
    // controlling terminal (protects against SIGHUP); it does NOT
    // remove the process from its systemd-assigned session scope, and
    // logind's default policy kills everything in that scope when the
    // owning login session's PAM stack closes -- which is what was
    // actually killing the server, independent of setsid. This
    // requires `loginctl enable-linger <user>` for the user manager to
    // stay alive independent of any active login session.
    let child = if let Ok(sudo_user) = std::env::var("SUDO_USER") {
        if let (Some(home), Some(uid)) = (get_user_home(&sudo_user), get_user_uid(&sudo_user)) {
            let _ = &home; // home kept for parity with the original branch shape
            let runtime_dir = format!("/run/user/{}", uid);
            let bus_addr = format!("unix:path={}/bus", runtime_dir);
            let mut cmd = std::process::Command::new("sudo");
            cmd.arg("-u")
                .arg(&sudo_user)
                .arg("env")
                .arg(format!("XDG_RUNTIME_DIR={}", runtime_dir))
                .arg(format!("DBUS_SESSION_BUS_ADDRESS={}", bus_addr))
                .arg("systemd-run")
                .arg("--user")
                .arg("--scope")
                .arg("--collect")
                .arg("--unit=corten-ninep-server")
                .arg("--")
                .arg(&exe)
                .arg("ninep-server")
                .arg("--db-path")
                .arg(db::get_db_path().to_string_lossy().as_ref())
                .arg("--log")
                .arg(&ninep_log_str);
            cmd.spawn()
        } else {
            let mut cmd = std::process::Command::new("setsid");
            cmd.arg(&exe)
                .arg("ninep-server")
                .arg("--db-path")
                .arg(db::get_db_path().to_string_lossy().as_ref())
                .arg("--log")
                .arg(&ninep_log_str);
            cmd.spawn()
        }
    } else {
        let mut cmd = std::process::Command::new("setsid");
        cmd.arg(&exe)
            .arg("ninep-server")
            .arg("--db-path")
            .arg(db::get_db_path().to_string_lossy().as_ref())
            .arg("--log")
            .arg(&ninep_log_str);
        cmd.spawn()
    };

    match child {
        Ok(c) => {
            let pid = c.id();
            if let Err(e) = write_pid_file_with_pid(pid) {
                eprintln!("Warning: could not write PID file: {}", e);
            }
            println!("9P server started with PID {}.", pid);
        }
        Err(e) => {
            eprintln!("Failed to start 9P server: {}", e);
            std::process::exit(1);
        }
    }
}

fn write_pid_file_with_pid(pid: u32) -> std::io::Result<()> {
    let pid_file = get_pid_file();
    if let Some(parent) = pid_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&pid_file, pid.to_string())
}

#[cfg(feature = "ninep")]
pub fn ninep_server_main() {
    // Explicitly ignore SIGPIPE. Writing to a socket after the peer
    // has reset the connection can raise SIGPIPE; its default
    // disposition terminates the whole process instantly with no
    // panic, no log line, and no way for our error handling to see
    // it. Rust normally ignores SIGPIPE at startup, but this process
    // is reached via setsid -> sudo -> corten, and we've observed
    // exactly this failure signature (silent whole-process death,
    // zero application-level trace) immediately after a peer-reset
    // connection. Ignoring it here is cheap and safe even if it
    // turns out to already be ignored.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    let rt = tokio::runtime::Runtime::new().unwrap();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        cleanup_pid_file();
    }));
    if let Err(e) = at_exit() {
        eprintln!("Error setting exit handler: {}", e);
    }
    rt.block_on(async {
        ninep_server::run_server().await.unwrap_or_else(|e| {
            eprintln!("9P server error: {}", e);
        });
    });
}

#[cfg(not(feature = "ninep"))]
pub fn ninep_server_main() {
    eprintln!("9P support not enabled. Rebuild with --features ninep.");
    std::process::exit(1);
}

fn at_exit() -> std::result::Result<(), std::boxed::Box<dyn std::error::Error>> {
    cleanup_pid_file();
    Ok(())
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

pub fn cmd_daemon() {
    crate::watcher::start_watcher();
}

pub fn cmd_suggest(path: Option<&str>) {
    let target = path.map(|p| p.to_string()).unwrap_or_else(|| ".".to_string());

    if Path::new(&target).is_dir() {
        crate::suggest::suggest_for_directory(&target);
    } else {
        crate::suggest::suggest_tags_for_path(&target);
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

    let canonical_path = std::fs::canonicalize(file_path)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| {
            eprintln!("Warning: Could not resolve absolute path for '{}', using as-is.", file_path);
            file_path.to_string()
        });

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
                    if let Err(e) = db::tag_file(&conn, &canonical_path, *id) {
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
        println!("Tagged '{}' with: {}", canonical_path, tagged.join(", "));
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

pub fn cmd_files(query: &str) {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    match db::query_files(&conn, query) {
        Ok(files) => {
            if files.is_empty() {
                println!("No files match the query.");
            } else {
                for file in files {
                    println!("{}", file);
                }
            }
        }
        Err(e) => {
            eprintln!("Error querying files: {}", e);
            std::process::exit(1);
        }
    }
}

pub async fn cmd_mcp(port: u16) {
    crate::mcp::server::start_server(port).await;
}