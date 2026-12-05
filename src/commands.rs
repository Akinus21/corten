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
    
    let sudoers_content = format!("%corten ALL=(ALL) NOPASSWD: {}\n", stable_exe_path().to_string_lossy());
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

/// Stop the 9P server's systemd --user service unit (started by
/// `start_ninep_server_bg`) and clean up the PID file. Called by
/// `corten unmount` so the user never has to manually run
/// `systemctl --user stop` or `pkill` themselves.
pub fn stop_ninep_server() {
    if let Ok(sudo_user) = std::env::var("SUDO_USER") {
        if let Some(uid) = get_user_uid(&sudo_user) {
            let runtime_dir = format!("/run/user/{}", uid);
            let bus_addr = format!("unix:path={}/bus", runtime_dir);
            let _ = std::process::Command::new("sudo")
                .arg("-u")
                .arg(&sudo_user)
                .arg("env")
                .arg(format!("XDG_RUNTIME_DIR={}", runtime_dir))
                .arg(format!("DBUS_SESSION_BUS_ADDRESS={}", bus_addr))
                .arg("systemctl")
                .arg("--user")
                .arg("stop")
                .arg("corten-ninep-server.service")
                .status();
        }
    }
    cleanup_pid_file();
}

/// Path to reference in generated systemd units and sudoers rules.
/// `current_exe()` resolves through Homebrew's bin symlink into the
/// versioned Cellar directory, which brew deletes on the next upgrade —
/// a unit or sudoers rule pointing there silently breaks on every
/// upgrade. When the exe lives in a Cellar layout, return the stable
/// `<prefix>/bin/<name>` symlink path instead.
fn stable_exe_path() -> std::path::PathBuf {
    let exe = std::env::current_exe()
        .unwrap_or_else(|_| std::path::PathBuf::from("corten"));
    let s = exe.to_string_lossy().to_string();
    if let Some(idx) = s.find("/Cellar/") {
        if let Some(name) = exe.file_name().map(|n| n.to_string_lossy().to_string()) {
            let stable = std::path::PathBuf::from(format!("{}/bin/{}", &s[..idx], name));
            if stable.exists() {
                return stable;
            }
        }
    }
    exe
}

pub fn start_ninep_server_bg() {
    cleanup_pid_file();

    let exe = stable_exe_path();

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

    // Launch as a genuine installed systemd --user service unit, not a
    // transient `systemd-run --scope`. Empirically, transient scopes
    // (even with --collect, even with explicit XDG_RUNTIME_DIR/
    // DBUS_SESSION_BUS_ADDRESS) still got reaped unpredictably in
    // testing -- only a real installed unit (ExecStart=, daemon-reload,
    // systemctl start) survived every reproduction. A real unit is
    // managed entirely by the persistent user service manager
    // (user@<uid>.service, kept alive by `loginctl enable-linger
    // <user>`), with no dependency on the process tree that requested
    // it or on any login session's lifecycle.
    let started = if let Ok(sudo_user) = std::env::var("SUDO_USER") {
        if let Some(uid) = get_user_uid(&sudo_user) {
            let runtime_dir = format!("/run/user/{}", uid);
            let bus_addr = format!("unix:path={}/bus", runtime_dir);
            let unit_name = "corten-ninep-server.service";
            let unit_contents = format!(
                "[Unit]\nDescription=Corten 9P server\n\n[Service]\nType=simple\nExecStart={} ninep-server --db-path {} --log {}\nRestart=no\n\n[Install]\nWantedBy=default.target\n",
                exe.to_string_lossy(),
                db::get_db_path().to_string_lossy(),
                ninep_log_str,
            );

            // Write the unit file as the target user (piped via stdin
            // to a shell running post-privilege-drop) so it lands with
            // correct ownership in their own systemd --user config dir
            // without needing a separate chown step.
            let write_ok = (|| -> std::io::Result<()> {
                let mut child = std::process::Command::new("sudo")
                    .arg("-u")
                    .arg(&sudo_user)
                    .arg("sh")
                    .arg("-c")
                    .arg(format!(
                        "mkdir -p ~/.config/systemd/user && cat > ~/.config/systemd/user/{}",
                        unit_name
                    ))
                    .stdin(std::process::Stdio::piped())
                    .spawn()?;
                if let Some(stdin) = child.stdin.as_mut() {
                    use std::io::Write;
                    stdin.write_all(unit_contents.as_bytes())?;
                }
                child.wait()?;
                Ok(())
            })()
            .is_ok();

            if write_ok {
                let systemctl_user = |args: &[&str]| -> bool {
                    std::process::Command::new("sudo")
                        .arg("-u")
                        .arg(&sudo_user)
                        .arg("env")
                        .arg(format!("XDG_RUNTIME_DIR={}", runtime_dir))
                        .arg(format!("DBUS_SESSION_BUS_ADDRESS={}", bus_addr))
                        .arg("systemctl")
                        .arg("--user")
                        .args(args)
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false)
                };

                systemctl_user(&["daemon-reload"]);
                // `enable --now` both starts it immediately (restarting
                // cleanly if a stale instance is somehow still around)
                // and, unlike plain `restart`, sets it to come back
                // automatically on future boots.
                systemctl_user(&["enable", "--now", unit_name])
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    };

    if started {
        if let Ok(sudo_user) = std::env::var("SUDO_USER") {
            if let Some(uid) = get_user_uid(&sudo_user) {
                let runtime_dir = format!("/run/user/{}", uid);
                let bus_addr = format!("unix:path={}/bus", runtime_dir);
                let pid_output = std::process::Command::new("sudo")
                    .arg("-u")
                    .arg(&sudo_user)
                    .arg("env")
                    .arg(format!("XDG_RUNTIME_DIR={}", runtime_dir))
                    .arg(format!("DBUS_SESSION_BUS_ADDRESS={}", bus_addr))
                    .arg("systemctl")
                    .arg("--user")
                    .arg("show")
                    .arg("-p")
                    .arg("MainPID")
                    .arg("--value")
                    .arg("corten-ninep-server.service")
                    .output();

                let pid = pid_output
                    .ok()
                    .and_then(|o| String::from_utf8(o.stdout).ok())
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .unwrap_or(0);

                if pid != 0 {
                    if let Err(e) = write_pid_file_with_pid(pid) {
                        eprintln!("Warning: could not write PID file: {}", e);
                    }
                    println!("9P server started with PID {}.", pid);
                    return;
                }
            }
        }
    }

    // Fall back to the old ad-hoc setsid spawn if we're not running
    // under sudo with a resolvable target user (e.g. no SUDO_USER, or
    // uid lookup failed) -- this path is not the persistent-service
    // path and can still be reaped by session teardown, but it's
    // better than nothing for that edge case.
    let mut cmd = std::process::Command::new("setsid");
    cmd.arg(&exe)
        .arg("ninep-server")
        .arg("--db-path")
        .arg(db::get_db_path().to_string_lossy().as_ref())
        .arg("--log")
        .arg(&ninep_log_str);
    let child = cmd.spawn();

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

/// Scan all configured watch directories and tag any new files found
/// under them, mirroring their folder structure as nested tags (same
/// as `corten tag-folder`). Safe to run repeatedly/periodically --
/// already-tagged files are silent no-ops, so this only does
/// meaningful work for genuinely new files since the last scan.
const WATCHER_SERVICE_NAME: &str = "corten-watcher-scan.service";
const WATCHER_TIMER_NAME: &str = "corten-watcher-scan.timer";

pub fn start_watcher_timer() {
    let exe = match stable_corten_path() {
        Some(p) => p,
        None => {
            eprintln!("Could not find 'corten' on PATH via `which`. Is it installed via Homebrew and on your PATH?");
            return;
        }
    };
    let config = crate::ai::config::load_watcher_config();
    if config.watch_dirs.is_empty() {
        eprintln!("No watch directories configured. Set [watcher] watch_dirs in ~/.config/corten/config.toml first.");
        return;
    }
    let interval = if config.scan_interval_minutes == 0 { 10 } else { config.scan_interval_minutes };

    let unit_dir = crate::ai::config::get_real_home_dir()
        .join(".config")
        .join("systemd")
        .join("user");
    if let Err(e) = std::fs::create_dir_all(&unit_dir) {
        eprintln!("Could not create systemd user unit directory: {}", e);
        return;
    }

    let service_contents = format!(
        "[Unit]\nDescription=Corten watch directory scan\n\n[Service]\nType=oneshot\nExecStart={} watch scan\n",
        exe,
    );
    let timer_contents = format!(
        "[Unit]\nDescription=Run Corten watch directory scan every {interval} minutes\n\n[Timer]\nOnActiveSec=30sec\nOnBootSec=1min\nOnUnitActiveSec={interval}min\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
        interval = interval,
    );

    if std::fs::write(unit_dir.join(WATCHER_SERVICE_NAME), service_contents).is_err()
        || std::fs::write(unit_dir.join(WATCHER_TIMER_NAME), timer_contents).is_err()
    {
        eprintln!("Could not write watcher systemd units");
        return;
    }

    let systemctl = |args: &[&str]| -> bool {
        std::process::Command::new("systemctl")
            .arg("--user")
            .args(args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };

    systemctl(&["daemon-reload"]);
    if systemctl(&["enable", "--now", WATCHER_TIMER_NAME]) {
        println!("Watch directory scanning started (every {} minutes).", interval);
    } else {
        eprintln!("Failed to start watcher timer. Check: systemctl --user status {}", WATCHER_TIMER_NAME);
    }
}

pub fn stop_watcher_timer() {
    let stopped = std::process::Command::new("systemctl")
        .args(["--user", "disable", "--now", WATCHER_TIMER_NAME])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if stopped {
        println!("Watch directory scanning stopped.");
    } else {
        eprintln!("Watcher timer was not running (or failed to stop).");
    }
}

pub fn watcher_timer_status() {
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "status", WATCHER_TIMER_NAME, "--no-pager"])
        .status();
}

pub fn cmd_watch_scan() {
    let config = crate::ai::config::load_watcher_config();
    if config.watch_dirs.is_empty() {
        println!("No watch directories configured. Set [watcher] watch_dirs in ~/.config/corten/config.toml");
        return;
    }

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    for dir in &config.watch_dirs {
        let expanded = if let Some(rest) = dir.strip_prefix("~/") {
            crate::ai::config::get_real_home_dir().join(rest)
        } else if dir == "~" {
            crate::ai::config::get_real_home_dir()
        } else {
            std::path::PathBuf::from(dir)
        };
        let canonical = match std::fs::canonicalize(&expanded) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("Skipping watch dir '{}': {}", dir, e);
                continue;
            }
        };
        let tag_name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "watched".to_string());

        let mut tagged = 0usize;
        let mut skipped = 0usize;
        tag_folder_walk(&conn, &canonical, &tag_name, true, &mut tagged, &mut skipped);
        if tagged > 0 {
            println!("{}: tagged {} new file(s) as '{}'", dir, tagged, tag_name);
        }
    }
}

pub fn cmd_tag_folder(folder_path: &str, tag_name: &str, recursive: bool) {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    let canonical_folder = match std::fs::canonicalize(folder_path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Could not resolve folder path '{}': {}", folder_path, e);
            std::process::exit(1);
        }
    };
    if !canonical_folder.is_dir() {
        eprintln!("'{}' is not a directory", folder_path);
        std::process::exit(1);
    }

    let base_tag_name = tag_name.trim().to_lowercase();

    println!(
        "Tagging files under {} with '{}' (mirroring subfolders as nested tags)...",
        canonical_folder.display(),
        base_tag_name
    );
    let mut tagged = 0usize;
    let mut skipped = 0usize;
    tag_folder_walk(&conn, &canonical_folder, &base_tag_name, recursive, &mut tagged, &mut skipped);

    println!(
        "Done: tagged {} file(s) under '{}'{}.",
        tagged,
        base_tag_name,
        if skipped > 0 { format!(" ({} skipped -- hidden or unreadable)", skipped) } else { String::new() }
    );
}

/// Walks a real directory, tagging files with a tag name that mirrors
/// the folder structure -- a file at <root>/Foo/Bar/doc.txt gets
/// tagged with "<current_tag_name>/Foo/Bar", not just
/// "<current_tag_name>". Each nested tag is created lazily (only
/// when a file actually needs it), so folders containing only other
/// folders don't generate empty, unused tags.
fn tag_folder_walk(
    conn: &rusqlite::Connection,
    dir: &std::path::Path,
    current_tag_name: &str,
    recursive: bool,
    tagged: &mut usize,
    skipped: &mut usize,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut current_tag_id: Option<i64> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            *skipped += 1;
            continue;
        }
        if path.is_dir() {
            if recursive {
                let nested_tag_name = format!("{}/{}", current_tag_name, name);
                tag_folder_walk(conn, &path, &nested_tag_name, recursive, tagged, skipped);
            }
            continue;
        }

        let tag_id = match current_tag_id {
            Some(id) => id,
            None => match db::create_tag_with_parents(conn, current_tag_name, &[]) {
                Ok(id) => {
                    current_tag_id = Some(id);
                    id
                }
                Err(_) => {
                    *skipped += 1;
                    continue;
                }
            },
        };

        let canonical_file = path.to_string_lossy().to_string();

        // Cheap existence check before hashing -- avoids re-hashing
        // every already-tagged file on every scan, which is both
        // slow at scale and was inflating the "tagged" count with
        // no-op re-tags rather than genuinely new files.
        let already_tagged: bool = conn
            .query_row(
                "SELECT 1 FROM file_tags WHERE file_path = ?1 AND tag_id = ?2",
                rusqlite::params![canonical_file, tag_id],
                |_| Ok(()),
            )
            .is_ok();
        if already_tagged {
            continue;
        }

        match db::tag_file(conn, &canonical_file, tag_id) {
            Ok(_) => {
                *tagged += 1;
                if *tagged % 50 == 0 {
                    println!("  ...{} files tagged so far", tagged);
                }
            }
            Err(_) => *skipped += 1,
        }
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

/// Resolve the stable, PATH-resolved corten binary location (the
/// Homebrew symlink Homebrew itself keeps pointed at whatever's
/// current) rather than current_exe(), which resolves through to the
/// versioned Cellar path -- correct at the moment it's read, but
/// wrong forever after, since `corten upgrade`'s cleanup step deletes
/// the old version's directory outright. Any path baked into a
/// persistent systemd unit file (one that isn't rewritten on every
/// invocation, like the Beams timer or Patina service) needs this,
/// not current_exe().
fn stable_corten_path() -> Option<String> {
    std::process::Command::new("which")
        .arg("corten")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

const AUTOMOUNT_SERVICE_NAME: &str = "corten-automount.service";

/// Install and enable a systemd --user unit that runs `corten mount`
/// automatically at boot/login. Uses `which corten` to find the
/// stable PATH-resolved binary (the Homebrew symlink Homebrew itself
/// keeps updated) rather than current_exe(), which resolves through
/// to the versioned Cellar path and would go stale the moment the
/// next `corten upgrade` removes that version's directory.
///
/// Note: `corten mount` re-execs itself via `sudo` internally using
/// its OWN current_exe() (the versioned path) -- for that to succeed
/// non-interactively at boot, a matching NOPASSWD sudoers rule is
/// needed. This function can't set that up itself (writing to
/// /etc/sudoers.d needs root), so it prints the exact rule to add.
pub fn enable_automount() {
    let stable_path = match stable_corten_path() {
        Some(p) => p,
        None => {
            eprintln!("Could not find 'corten' on PATH via `which`. Is it installed via Homebrew and on your PATH?");
            return;
        }
    };

    let unit_dir = crate::ai::config::get_real_home_dir()
        .join(".config")
        .join("systemd")
        .join("user");
    if let Err(e) = std::fs::create_dir_all(&unit_dir) {
        eprintln!("Could not create systemd user unit directory: {}", e);
        return;
    }

    let service_contents = format!(
        "[Unit]\nDescription=Corten automount at boot/login\n\n[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart={} mount\n\n[Install]\nWantedBy=default.target\n",
        stable_path,
    );
    if std::fs::write(unit_dir.join(AUTOMOUNT_SERVICE_NAME), service_contents).is_err() {
        eprintln!("Could not write automount systemd unit");
        return;
    }

    let systemctl = |args: &[&str]| -> bool {
        std::process::Command::new("systemctl")
            .arg("--user")
            .args(args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    systemctl(&["daemon-reload"]);
    if systemctl(&["enable", AUTOMOUNT_SERVICE_NAME]) {
        println!("Automount enabled -- corten mount will run automatically at boot/login.");
    } else {
        eprintln!("Failed to enable automount unit.");
        return;
    }

    println!();
    println!("IMPORTANT: `corten mount` needs root, and re-execs itself via sudo internally.");
    println!("For that to work without a password prompt at boot, add this sudoers rule");
    println!("(as root, e.g. via `sudo visudo -f /etc/sudoers.d/corten-automount`):");
    println!();
    println!(
        "    {} ALL=(root) NOPASSWD: /home/linuxbrew/.linuxbrew/Cellar/corten/*/bin/corten mount",
        whoami()
    );
    println!();
    println!("(the wildcard is needed because that Cellar path's version component changes on every `corten upgrade`)");
    println!("Verify the file with `sudo visudo -c` before trusting it.");
}

pub fn disable_automount() {
    let stopped = std::process::Command::new("systemctl")
        .args(["--user", "disable", AUTOMOUNT_SERVICE_NAME])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if stopped {
        println!("Automount disabled.");
    } else {
        eprintln!("Automount unit was not enabled (or failed to disable).");
    }
}

fn whoami() -> String {
    std::process::Command::new("whoami")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "<your-username>".to_string())
}

pub async fn cmd_mcp(port: u16) {
    crate::mcp::server::start_server(port).await;
}

/// The actual blocking Patina server process. This is what the
/// systemd unit's ExecStart runs; `corten patina start` installs and
/// starts that unit rather than running this directly, so the server
/// keeps running after the invoking terminal closes.
pub async fn cmd_patina_serve() {
    let config = crate::ai::config::load_patina_config();
    crate::patina::server::start_server(config.port).await;
}

const BEAMS_SERVICE_NAME: &str = "corten-beams-sync.service";
const BEAMS_TIMER_NAME: &str = "corten-beams-sync.timer";

/// Install and start a systemd --user timer that runs `corten beams
/// sync` periodically. Like Patina, this never needs root -- it's a
/// plain scheduled command as the invoking user.
pub fn start_beams_timer() {
    let exe = match stable_corten_path() {
        Some(p) => p,
        None => {
            eprintln!("Could not find 'corten' on PATH via `which`. Is it installed via Homebrew and on your PATH?");
            return;
        }
    };
    let config = crate::ai::config::load_beams_config();
    if config.peer_url.is_empty() {
        eprintln!("No peer_url configured. Set [beams] peer_url in ~/.config/corten/config.toml first.");
        return;
    }
    let interval = if config.sync_interval_minutes == 0 { 5 } else { config.sync_interval_minutes };

    let unit_dir = crate::ai::config::get_real_home_dir()
        .join(".config")
        .join("systemd")
        .join("user");
    if let Err(e) = std::fs::create_dir_all(&unit_dir) {
        eprintln!("Could not create systemd user unit directory: {}", e);
        return;
    }

    let service_contents = format!(
        "[Unit]\nDescription=Corten Beams sync\n\n[Service]\nType=oneshot\nExecStart={} beams sync\n",
        exe,
    );
    let timer_contents = format!(
        "[Unit]\nDescription=Run Corten Beams sync every {interval} minutes\n\n[Timer]\nOnActiveSec=30sec\nOnBootSec=1min\nOnUnitActiveSec={interval}min\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
        interval = interval,
    );

    if std::fs::write(unit_dir.join(BEAMS_SERVICE_NAME), service_contents).is_err()
        || std::fs::write(unit_dir.join(BEAMS_TIMER_NAME), timer_contents).is_err()
    {
        eprintln!("Could not write Beams sync systemd units");
        return;
    }

    let systemctl = |args: &[&str]| -> bool {
        std::process::Command::new("systemctl")
            .arg("--user")
            .args(args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };

    systemctl(&["daemon-reload"]);
    if systemctl(&["enable", "--now", BEAMS_TIMER_NAME]) {
        println!("Beams periodic sync started (every {} minutes).", interval);
    } else {
        eprintln!("Failed to start Beams sync timer. Check: systemctl --user status {}", BEAMS_TIMER_NAME);
    }
}

pub fn stop_beams_timer() {
    let stopped = std::process::Command::new("systemctl")
        .args(["--user", "disable", "--now", BEAMS_TIMER_NAME])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if stopped {
        println!("Beams periodic sync stopped.");
    } else {
        eprintln!("Beams sync timer was not running (or failed to stop).");
    }
}

pub fn beams_timer_status() {
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "status", BEAMS_TIMER_NAME, "--no-pager"])
        .status();
}

pub async fn cmd_beams_sync() {
    let config = crate::ai::config::load_beams_config();
    if config.peer_url.is_empty() {
        eprintln!("No peer_url configured. Set [beams] peer_url in ~/.config/corten/config.toml");
        std::process::exit(1);
    }
    match crate::beams::client::sync(&config.peer_url).await {
        Ok(msg) => {
            println!("{}", msg);
            crate::logging::info(&format!("beams sync: {}", msg));
        }
        Err(e) => {
            eprintln!("Sync failed: {}", e);
            crate::logging::error(&format!("beams sync failed: {}", e));
            std::process::exit(1);
        }
    }
}

/// Fire off `corten beams sync` as a detached background process --
/// called after mount/unmount so a session's changes get reconciled
/// automatically without making mount/unmount block on network
/// reachability (which would badly hurt the offline-capable design
/// if the peer happens to be unreachable at that moment). Only
/// spawns if peer_url is actually configured, so devices not using
/// Beams don't get a confusing background error on every mount.
pub fn spawn_background_sync() {
    let config = crate::ai::config::load_beams_config();
    if config.peer_url.is_empty() {
        return;
    }
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return,
    };
    let _ = std::process::Command::new(exe)
        .args(["beams", "sync"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Split "tag/path/filename" into (tag_name, file_name) -- the tag
/// is everything except the last component, which is the filename.
fn split_tag_and_filename(input: &str) -> Option<(String, String)> {
    let trimmed = input.trim_matches('/');
    let idx = trimmed.rfind('/')?;
    let (tag, file) = trimmed.split_at(idx);
    Some((tag.to_string(), file.trim_start_matches('/').to_string()))
}

pub fn cmd_file_history(tag_and_filename: &str) {
    let Some((tag_name, file_name)) = split_tag_and_filename(tag_and_filename) else {
        eprintln!("Usage: corten file-history <tag>/<filename>");
        std::process::exit(1);
    };
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };
    let mut stmt = match conn.prepare(
        "SELECT id, content_hash, device_id, timestamp FROM file_versions WHERE tag_name = ?1 AND file_name = ?2 ORDER BY timestamp DESC",
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("DB error: {}", e);
            std::process::exit(1);
        }
    };
    let versions: Vec<(i64, String, String, i64)> = stmt
        .query_map(rusqlite::params![tag_name, file_name], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .unwrap_or_default();

    if versions.is_empty() {
        println!("No archived versions for {}/{}.", tag_name, file_name);
        return;
    }
    println!("Archived versions of {}/{} (newest first):", tag_name, file_name);
    for (id, hash, device_id, ts) in &versions {
        let when = std::process::Command::new("date")
            .arg("-d")
            .arg(format!("@{}", ts))
            .arg("+%Y-%m-%d %H:%M:%S")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|| ts.to_string());
        println!("  [{}] {} -- from device {} -- hash {}", id, when, device_id, &hash[..hash.len().min(12)]);
    }
    println!("\nRun `corten restore-version {} <id>` to bring one back as the current version.", tag_and_filename);
}

pub fn cmd_restore_version(tag_and_filename: &str, version_id: i64) {
    let Some((tag_name, file_name)) = split_tag_and_filename(tag_and_filename) else {
        eprintln!("Usage: corten restore-version <tag>/<filename> <version-id>");
        std::process::exit(1);
    };
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };
    let archived_path: Option<String> = conn
        .query_row(
            "SELECT archived_path FROM file_versions WHERE id = ?1 AND tag_name = ?2 AND file_name = ?3",
            rusqlite::params![version_id, tag_name, file_name],
            |row| row.get(0),
        )
        .ok();
    let Some(archived_path) = archived_path else {
        eprintln!("No such version: id {} for {}/{}", version_id, tag_name, file_name);
        std::process::exit(1);
    };
    if !std::path::Path::new(&archived_path).exists() {
        eprintln!("Archived bytes for this version are missing on disk ({}).", archived_path);
        std::process::exit(1);
    }

    // Restore into managed storage under its original name, then tag
    // it normally -- this logs a fresh tag_file event with the
    // current timestamp, so it correctly wins as the new active
    // version, and whatever it replaces gets archived in turn via
    // the same conflict-resolution path as any other edit.
    let home = crate::ai::config::get_real_home_dir();
    let dest_dir = home.join("Documents");
    if let Err(e) = std::fs::create_dir_all(&dest_dir) {
        eprintln!("Could not create restore destination: {}", e);
        std::process::exit(1);
    }
    let dest_path = dest_dir.join(&file_name);
    if let Err(e) = std::fs::copy(&archived_path, &dest_path) {
        eprintln!("Could not restore file: {}", e);
        std::process::exit(1);
    }

    let tag_id = match db::create_tag_with_parents(&conn, &tag_name, &[]) {
        Ok(id) => id,
        Err(e) => {
            eprintln!("Could not resolve tag '{}': {}", tag_name, e);
            std::process::exit(1);
        }
    };
    if let Err(e) = db::files::tag_file(&conn, &dest_path.to_string_lossy(), tag_id) {
        eprintln!("Restored the file but could not tag it: {}", e);
        std::process::exit(1);
    }

    println!("Restored version {} of {}/{} to {}.", version_id, tag_name, file_name, dest_path.display());
}

pub fn cmd_delete_tag(tag_name: &str, force: bool) {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            std::process::exit(1);
        }
    };

    let all_tags = match db::get_all_tags(&conn) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Error reading tags: {}", e);
            std::process::exit(1);
        }
    };

    let prefix = format!("{}/", tag_name);
    let affected: Vec<String> = all_tags
        .iter()
        .filter(|(_, name, _)| name == tag_name || name.starts_with(&prefix))
        .map(|(_, name, _)| name.clone())
        .collect();

    if affected.is_empty() {
        eprintln!("No such tag: {}", tag_name);
        std::process::exit(1);
    }

    let has_children = affected.len() > 1;
    let has_files = match db::get_all_file_tags(&conn) {
        Ok(file_tags) => file_tags.iter().any(|(_, _, tn, _)| affected.contains(tn)),
        Err(_) => false,
    };

    if (has_children || has_files) && !force {
        eprintln!("'{}' has nested tags and/or tagged files -- refusing to delete.", tag_name);
        if has_children {
            eprintln!("  Nested tags that would also be deleted: {}", affected.len() - 1);
        }
        if has_files {
            eprintln!("  Files would be untagged (not deleted -- real files are never touched).");
        }
        eprintln!("Run with --force to delete '{}' and everything under it.", tag_name);
        std::process::exit(1);
    }

    // Delete deepest-first so a tag's children are always gone before
    // the tag itself, even though delete_tag also cleans up its own
    // file_tags rows regardless of order.
    let mut ordered = affected.clone();
    ordered.sort_by_key(|n| std::cmp::Reverse(n.len()));

    let mut deleted = 0usize;
    for name in &ordered {
        match db::delete_tag(&conn, name) {
            Ok(_) => deleted += 1,
            Err(e) => eprintln!("Failed to delete '{}': {}", name, e),
        }
    }

    println!(
        "Deleted {} tag(s). Real files were never touched, only untagged.",
        deleted
    );
}

pub fn cmd_fsck() {
    let conn = match crate::db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("DB error: {}", e);
            std::process::exit(1);
        }
    };
    match crate::db::fsck::run(&conn) {
        Ok(report) => {
            for (old, new) in &report.repaired {
                println!("Repaired: {} -> {}", old, new);
            }
            for old in &report.removed {
                println!("Removed (file not found anywhere): {}", old);
            }
            for (old, candidates) in &report.ambiguous {
                println!("Ambiguous, needs manual resolution: {}", old);
                for c in candidates {
                    println!("    candidate: {}", c);
                }
            }
            println!(
                "\nfsck complete: {} repaired, {} removed, {} ambiguous (unresolved)",
                report.repaired.len(),
                report.removed.len(),
                report.ambiguous.len()
            );
        }
        Err(e) => {
            eprintln!("fsck failed: {}", e);
            std::process::exit(1);
        }
    }
}

pub fn cmd_beams_backfill() {
    let conn = match crate::db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("DB error: {}", e);
            std::process::exit(1);
        }
    };
    match crate::db::backfill(&conn) {
        Ok((tags, files)) => {
            println!(
                "Backfilled {} tag(s) and {} file association(s) into the sync log.",
                tags, files
            );
            println!("Run this on the other device too, then `corten beams sync` on either side to reconcile.");
        }
        Err(e) => {
            eprintln!("Backfill failed: {}", e);
            std::process::exit(1);
        }
    }
}

const PATINA_UNIT_NAME: &str = "corten-patina.service";

/// Install (if needed) and start the Patina systemd --user service.
/// Patina never needs root, so unlike the 9P server this runs
/// entirely as the invoking user -- no sudo re-exec required.
pub fn start_patina() {
    let exe = match stable_corten_path() {
        Some(p) => p,
        None => {
            eprintln!("Could not find 'corten' on PATH via `which`. Is it installed via Homebrew and on your PATH?");
            return;
        }
    };

    let unit_dir = crate::ai::config::get_real_home_dir()
        .join(".config")
        .join("systemd")
        .join("user");
    if let Err(e) = std::fs::create_dir_all(&unit_dir) {
        eprintln!("Could not create systemd user unit directory: {}", e);
        return;
    }
    let unit_path = unit_dir.join(PATINA_UNIT_NAME);
    let unit_contents = format!(
        "[Unit]\nDescription=Corten Patina web UI\n\n[Service]\nType=simple\nExecStart={} patina serve\nRestart=on-failure\n",
        exe,
    );
    if let Err(e) = std::fs::write(&unit_path, unit_contents) {
        eprintln!("Could not write Patina systemd unit: {}", e);
        return;
    }

    let systemctl = |args: &[&str]| -> bool {
        std::process::Command::new("systemctl")
            .arg("--user")
            .args(args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };

    systemctl(&["daemon-reload"]);
    if systemctl(&["restart", PATINA_UNIT_NAME]) {
        let config = crate::ai::config::load_patina_config();
        println!("Patina started on port {}.", config.port);
    } else {
        eprintln!("Failed to start Patina. Check: systemctl --user status {}", PATINA_UNIT_NAME);
    }
}

pub fn stop_patina() {
    let stopped = std::process::Command::new("systemctl")
        .arg("--user")
        .arg("stop")
        .arg(PATINA_UNIT_NAME)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if stopped {
        println!("Patina stopped.");
    } else {
        eprintln!("Patina was not running (or failed to stop).");
    }
}

pub fn patina_status() {
    let _ = std::process::Command::new("systemctl")
        .arg("--user")
        .arg("status")
        .arg(PATINA_UNIT_NAME)
        .arg("--no-pager")
        .status();
}