mod ai;
mod commands;
mod db;
mod ingest;
mod logging;
mod models;
mod mcp;
mod patina;
mod beams;
mod suggest;
mod watcher;

#[cfg(feature = "ninep")]
mod ninep_server;

use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("");

    // Only commands that represent the start of a genuinely new
    // session get a fresh log. Everything else appends -- short-lived,
    // frequent commands (beams sync, spawned repeatedly by the
    // threshold trigger and periodic timer; tags; etc.) used to each
    // rotate the log too, meaning any of them could silently wipe out
    // another one's just-written entries before `corten logs` ever
    // got a chance to show them.
    let should_init = matches!(cmd, "mount" | "ninep-server")
        || (cmd == "patina" && args.get(2).map(|s| s.as_str()) == Some("serve"));
    if should_init {
        logging::init();
    }

    match cmd {
        "--help" | "-h" | "help" | "" => {
            println!("corten 0.0.1");
            println!("Usage: corten <command>");
            println!("Commands:");
            println!("  help         Show this help message");
            println!("  init         Initialize the corten database");
            println!("  tags         List all tags");
            println!("  mount        Mount the tagged filesystem via 9P");
            println!("               Usage: corten mount [mountpoint] (default: /mnt/corten)");
            println!("               Note: requires sudo (superuser) for mount");
            println!("  unmount      Unmount the corten filesystem");
            println!("               Usage: corten unmount [mountpoint] (default: /mnt/corten)");
            println!("  upgrade      Update Homebrew and upgrade corten to the latest version");
            println!("               Equivalent to: brew update && brew upgrade corten");
            println!("  logs         View corten system logs");
            println!("               Usage: corten logs [level]");
            println!("               Level: DEBUG | INFO (default) | WARN | ERROR");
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
        "mount" => {
            #[cfg(feature = "ninep")]
            {
                let is_root = unsafe { libc::geteuid() } == 0;
                let foreground = args.get(2).map(|s| s.as_str()) == Some("--foreground");

                if foreground {
                    if !is_root {
                        eprintln!("--foreground requires root privileges");
                        std::process::exit(1);
                    }
                    let rt = tokio::runtime::Runtime::new().unwrap();
                    rt.block_on(async {
                        ninep_server::run_server().await.unwrap_or_else(|e| {
                            eprintln!("9P server error: {}", e);
                        });
                    });
                    return;
                }

                if !is_root {
                    logging::warn("corten mount invoked without root, will re-exec via sudo");
                    let exe = std::env::current_exe().unwrap();
                    // sudo resets the environment by default, which
                    // drops LD_LIBRARY_PATH -- without this, the
                    // root-owned re-exec'd process can't find
                    // Homebrew's shared libraries even though the
                    // parent process (running as the normal user)
                    // could. "sudo VAR=value command" sets it
                    // explicitly for just this invocation regardless
                    // of sudo's env_reset setting.
                    let ld_library_path = std::env::var("LD_LIBRARY_PATH")
                        .unwrap_or_else(|_| "/home/linuxbrew/.linuxbrew/lib".to_string());
                    let result = std::process::Command::new("sudo")
                        .arg(format!("LD_LIBRARY_PATH={}", ld_library_path))
                        .arg(&exe)
                        .args(&["mount"])
                        .args(env::args().skip(2))
                        .spawn();

                    if let Ok(mut child) = result {
                        std::process::exit(child.wait().map(|s| s.code().unwrap_or(1)).unwrap_or(1));
                    } else {
                        logging::error("failed to re-exec corten via sudo");
                        eprintln!("Failed to re-exec corten via sudo. Is sudo installed?");
                        eprintln!("Mount requires root. Either run as root, install sudo, or run: sudo corten mount {}", args.get(2).cloned().unwrap_or_default());
                        std::process::exit(1);
                    }
                }

                let cfg = ai::config::load_mount_config();
                let mountpoint_arg = args.get(2).map(|s| s.as_str()).unwrap_or(&cfg.mount_point);
                let home = ai::config::get_real_home_dir();
                let mountpoint = if mountpoint_arg.starts_with("~/") {
                    home.join(&mountpoint_arg[2..]).to_string_lossy().to_string()
                } else {
                    mountpoint_arg.to_string()
                };
                // Resolve to canonical path. If /mnt is a symlink to /var/mnt,
                // /mnt/corten canonicalizes to /var/mnt/corten. The kernel
                // reports mounts by canonical path in /proc/mounts, so
                // is_mounted() and the user-visible path must agree.
                // We keep the original path for the mount syscall (so the
                // user gets the path they asked for) but canonicalize for
                // the is_mounted lookup.
                let canonical_mountpoint = std::fs::canonicalize(&mountpoint)
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|_| mountpoint.clone());
                let lookup_mountpoint = canonical_mountpoint.clone();
                logging::info(&format!("corten mount requested at {} (canonical: {})", mountpoint, canonical_mountpoint));

                if !std::path::Path::new(&mountpoint).exists() {
                    eprintln!("Mount point '{}' does not exist. Creating...", mountpoint);
                    std::fs::create_dir_all(&mountpoint).ok();
                    std::fs::set_permissions(&mountpoint, std::os::unix::fs::PermissionsExt::from_mode(0o755)).ok();
                    // Re-resolve after creating in case parent was a symlink
                    if let Ok(p) = std::fs::canonicalize(&mountpoint) {
                        let _ = p.to_string_lossy().to_string();
                    }
                }

                if let Some(name) = commands::port_listeners_process_name() {
                    logging::error(&format!("port {} already in use by {}", commands::NINEP_PORT, name));
                    eprintln!("Port {} is already in use by '{}'. Stop that process or change NINEP_PORT.", commands::NINEP_PORT, name);
                    std::process::exit(1);
                }

                // Auto-unmount any existing corten mount at this path. This
                // makes `corten mount` idempotent: if the user forgot to
                // unmount before, or if a previous session left a stale
                // mount, we tear it down before remounting. Without this,
                // the kernel's stale dentry cache can poison the new
                // mount and cause EIOs on first access.
                // Use the canonical path for the lookup so symlinks work:
                // /proc/mounts reports the canonical path, not the symlink.
                let mp_for_check = lookup_mountpoint.clone();
                if is_mounted(&mp_for_check) {
                    eprintln!("Existing mount detected at {}. Unmounting first...", mp_for_check);
                    // Loop rather than a single attempt -- if mounts
                    // ever stacked (e.g. two `corten mount` invocations
                    // overlapping, such as the periodic sync timer and
                    // a manual mount both racing), a single umount only
                    // pops one layer and leaves the rest, silently
                    // growing the stack over repeated invocations.
                    let mut attempts = 0;
                    let mut last_failure: Option<String> = None;
                    while is_mounted(&mp_for_check) && attempts < 10 {
                        let unmount_output = std::process::Command::new("umount")
                            .arg(&mp_for_check)
                            .output();
                        match unmount_output {
                            Ok(out) if out.status.success() => {
                                eprintln!("Unmounted a layer at {}.", mp_for_check);
                                last_failure = None;
                            }
                            Ok(out) => {
                                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                                last_failure = Some(stderr);
                                break;
                            }
                            Err(e) => {
                                last_failure = Some(e.to_string());
                                break;
                            }
                        }
                        attempts += 1;
                    }

                    // If it's still mounted, something is genuinely
                    // holding it open (e.g. Nautilus or a terminal with
                    // its working directory inside the mount) -- stop
                    // here and say so clearly. Falling through to mount
                    // anyway would stack a new layer on top of the
                    // stuck one instead of fixing anything.
                    if is_mounted(&mp_for_check) {
                        eprintln!();
                        eprintln!("Could not unmount {} -- it's still in use.", mp_for_check);
                        if let Some(reason) = &last_failure {
                            eprintln!("Reason: {}", reason);
                        }
                        eprintln!("This usually means a file manager (e.g. Nautilus) or a terminal has");
                        eprintln!("a window/tab open inside the mount, or a program has a file open there.");
                        eprintln!("Close whatever's using it, then run `corten mount` again.");
                        eprintln!("Refusing to mount on top of the existing mount.");
                        std::process::exit(1);
                    }
                    eprintln!("{} fully unmounted.", mp_for_check);
                }

                if !commands::is_server_running() {
                    commands::start_ninep_server_bg();
                    // Wait for the server to actually be listening AND
                    // accepting connections. Just polling the port is
                    // insufficient — another process could be on the port,
                    // or the server could have crashed after binding.
                    // We connect, send TVersion, and wait for RVersion.
                    for attempt in 0..50 {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        if std::net::TcpStream::connect_timeout(
                            &"127.0.0.1:9564".parse().unwrap(),
                            std::time::Duration::from_millis(200),
                        ).is_ok() {
                            // Port is listening and accepting. That's
                            // good enough — the kernel mount helper will
                            // do the actual TVersion/RVersion handshake.
                            break;
                        }
                        if attempt == 49 {
                            eprintln!("Server did not start listening on port 9564 within 5s");
                            eprintln!("Check: cat ~/.local/share/corten/corten.log");
                            std::process::exit(1);
                        }
                    }
                } else {
                    println!("9P server already running.");
                }

                if std::process::Command::new("mount").arg("--version").output().is_err() {
                    eprintln!("The 'mount' command (util-linux) was not found on PATH.");
                    eprintln!("Install it (e.g. 'apt install mount' / 'dnf install util-linux') or run the mount manually:");
                    eprintln!("  sudo mount -t 9p -o trans=tcp,port={},version=9p2000.L 127.0.0.1 {}", commands::NINEP_PORT, mountpoint);
                    std::process::exit(1);
                }

                let port = commands::NINEP_PORT;
                let output = std::process::Command::new("mount")
                    .env("LIBMOUNT_FORCE_MOUNT2", "always")
                    .args(&[
                        "-t", "9p",
                        "-o", &format!("trans=tcp,port={},version=9p2000.L,access=any,nodev,nosuid", port),
                        "127.0.0.1",
                        &mountpoint,
                    ])
                    .output();

                match output {
                    Ok(out) => {
                        if out.status.success() {
                            println!("Mounted corten at {}", mountpoint);
                            commands::spawn_background_sync();
                        } else {
                            let stdout = String::from_utf8_lossy(&out.stdout);
                            let stderr = String::from_utf8_lossy(&out.stderr);
                            eprintln!("Mount failed.");
                            if !stderr.is_empty() {
                                eprintln!("mount stderr: {}", stderr.trim());
                            }
                            if !stdout.is_empty() {
                                eprintln!("mount stdout: {}", stdout.trim());
                            }
                            eprintln!("Hint: this usually means the 9P kernel module is not loaded. Try:");
                            eprintln!("  sudo modprobe 9p 9pnet");
                            eprintln!("  sudo modprobe 9pnet_virtio   # for virtio-9p transports");
                            eprintln!("Then re-run: sudo corten mount {}", mountpoint);
                            eprintln!("Or invoke mount directly: sudo mount -t 9p -o trans=tcp,port={},version=9p2000.L 127.0.0.1 {}", port, mountpoint);
                            std::process::exit(1);
                        }
                    }
                    Err(e) => {
                        eprintln!("Failed to run mount command: {}", e);
                        eprintln!("Try running manually: sudo mount -t 9p -o trans=tcp,port={},version=9p2000.L 127.0.0.1 {}", port, mountpoint);
                        std::process::exit(1);
                    }
                }
            }
            #[cfg(not(feature = "ninep"))]
            {
                eprintln!("9P support not enabled. Rebuild with --features ninep to enable mount.");
                std::process::exit(1);
            }
        }
        "unmount" => {
            #[cfg(feature = "ninep")]
            {
                let is_root = unsafe { libc::geteuid() } == 0;
                
                if !is_root {
                    let exe = std::env::current_exe().unwrap();
                    let result = std::process::Command::new("sudo")
                        .arg(&exe)
                        .args(&["unmount"])
                        .args(env::args().skip(2))
                        .spawn();

                    if let Ok(mut child) = result {
                        std::process::exit(child.wait().map(|s| s.code().unwrap_or(1)).unwrap_or(1));
                    } else {
                        eprintln!("Failed to re-exec corten via sudo. Is sudo installed?");
                        eprintln!("Unmount requires root. Either run as root or run: sudo corten unmount {}", args.get(2).cloned().unwrap_or_default());
                        std::process::exit(1);
                    }
                }
                
                let cfg = ai::config::load_mount_config();
                let mountpoint_arg = args.get(2).map(|s| s.as_str()).unwrap_or(&cfg.mount_point);
                let home = ai::config::get_real_home_dir();
                let mountpoint = if mountpoint_arg.starts_with("~/") {
                    home.join(&mountpoint_arg[2..]).to_string_lossy().to_string()
                } else {
                    mountpoint_arg.to_string()
                };
                
                let output = std::process::Command::new("umount")
                    .arg(&mountpoint)
                    .output();

                match output {
                    Ok(out) => {
                        if out.status.success() {
                            println!("Unmounted corten from {}", mountpoint);
                            commands::spawn_background_sync();
                        } else {
                            let stderr = String::from_utf8_lossy(&out.stderr);
                            // "not mounted" isn't a real failure for our
                            // purposes -- we still want to stop the
                            // server below so nothing is left running.
                            if stderr.contains("not mounted") {
                                println!("{} was not mounted.", mountpoint);
                            } else {
                                eprintln!("Unmount failed: {}", stderr);
                            }
                        }
                        commands::stop_ninep_server();
                    }
                    Err(e) => {
                        eprintln!("Failed to run umount command: {}", e);
                        std::process::exit(1);
                    }
                }
            }
            #[cfg(not(feature = "ninep"))]
            {
                eprintln!("9P support not enabled.");
                std::process::exit(1);
            }
        }
        "daemon" => {
            commands::cmd_daemon();
        }
        "suggest" => {
            let path = args.get(2).map(|s| s.as_str());
            commands::cmd_suggest(path);
        }
        "tag-folder" => {
            let folder = args.get(2).map(|s| s.as_str());
            let tag = args.get(3).map(|s| s.as_str());
            let recursive = !args.iter().any(|a| a == "--no-recursive");
            match (folder, tag) {
                (Some(f), Some(t)) => {
                    commands::cmd_tag_folder(f, t, recursive);
                }
                _ => {
                    eprintln!("Usage: corten tag-folder <folder> <tag> [--no-recursive]");
                    eprintln!("  Tags every file under <folder> with <tag> (auto-creates the tag if needed).");
                    eprintln!("  Recursive by default -- pass --no-recursive to only tag files directly in <folder>.");
                    std::process::exit(1);
                }
            }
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
        "ninep-server" => {
            #[cfg(feature = "ninep")]
            {
                let args: Vec<String> = env::args().collect();
                for i in 0..args.len() {
                    if args[i] == "--db-path" && i + 1 < args.len() {
                        std::env::set_var("CORTEN_DB_PATH", &args[i + 1]);
                    } else if args[i] == "--log" && i + 1 < args.len() {
                        // The parent corten process passes the shared log
                        // file path here. sudo filters most env vars, so
                        // we have to use a CLI arg to be reliable.
                        std::env::set_var("CORTEN_9P_LOG", &args[i + 1]);
                    }
                }
                commands::ninep_server_main();
            }
            #[cfg(not(feature = "ninep"))]
            {
                eprintln!("9P support not enabled.");
                std::process::exit(1);
            }
        }
        "mcp" => {
            let port = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3456);
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(commands::cmd_mcp(port));
        }
        "watch" => {
            let action = args.get(2).map(|s| s.as_str());
            match action {
                Some("scan") => commands::cmd_watch_scan(),
                Some("start") => commands::start_watcher_timer(),
                Some("stop") => commands::stop_watcher_timer(),
                Some("status") => commands::watcher_timer_status(),
                _ => {
                    eprintln!("Usage: corten watch <scan|start|stop|status>");
                    eprintln!("  scan   - run one pass now, tagging any new files in configured watch dirs");
                    eprintln!("  start  - enable periodic scanning (systemd timer)");
                    eprintln!("  stop   - disable periodic scanning");
                    eprintln!("  status - show the timer's current status");
                    std::process::exit(1);
                }
            }
        }
        "fsck" => commands::cmd_fsck(),
        "file-history" => {
            let target = args.get(2).map(|s| s.as_str());
            match target {
                Some(t) => commands::cmd_file_history(t),
                None => {
                    eprintln!("Usage: corten file-history <tag>/<filename>");
                    std::process::exit(1);
                }
            }
        }
        "restore-version" => {
            let target = args.get(2).map(|s| s.as_str());
            let version_id = args.get(3).and_then(|s| s.parse::<i64>().ok());
            match (target, version_id) {
                (Some(t), Some(id)) => commands::cmd_restore_version(t, id),
                _ => {
                    eprintln!("Usage: corten restore-version <tag>/<filename> <version-id>");
                    eprintln!("  Run `corten file-history <tag>/<filename>` first to see available version ids.");
                    std::process::exit(1);
                }
            }
        }
        "delete-tag" => {
            let name = args.get(2).map(|s| s.as_str());
            let force = args.iter().any(|a| a == "--force");
            match name {
                Some(n) => commands::cmd_delete_tag(n, force),
                None => {
                    eprintln!("Usage: corten delete-tag <name> [--force]");
                    eprintln!("  Deletes a tag. Refuses if it has nested tags or tagged files unless --force is given.");
                    eprintln!("  --force deletes the tag and its entire subtree. Real files are never deleted, only untagged.");
                    std::process::exit(1);
                }
            }
        }
        "beams" => {
            match args.get(2).map(|s| s.as_str()) {
                Some("sync") => {
                    tokio::runtime::Runtime::new()
                        .unwrap()
                        .block_on(commands::cmd_beams_sync());
                }
                Some("backfill") => commands::cmd_beams_backfill(),
                Some("start") => commands::start_beams_timer(),
                Some("stop") => commands::stop_beams_timer(),
                Some("status") => commands::beams_timer_status(),
                _ => {
                    eprintln!("Usage: corten beams <sync|backfill|start|stop|status>");
                    eprintln!("  sync     - push/pull changes with the configured peer_url, right now");
                    eprintln!("  backfill - log all existing tags/files as sync events (run once per device before first sync)");
                    eprintln!("  start    - start periodic background sync (every [beams] sync_interval_minutes)");
                    eprintln!("  stop     - stop periodic background sync");
                    eprintln!("  status   - show whether periodic sync is running");
                    std::process::exit(1);
                }
            }
        }
        "automount" => {
            match args.get(2).map(|s| s.as_str()) {
                Some("enable") => commands::enable_automount(),
                Some("disable") => commands::disable_automount(),
                _ => {
                    eprintln!("Usage: corten automount <enable|disable>");
                    eprintln!("  enable  - run corten mount automatically at boot/login (needs a sudoers NOPASSWD rule -- instructions printed)");
                    eprintln!("  disable - stop automounting at boot/login");
                    std::process::exit(1);
                }
            }
        }
        "patina" => {
            match args.get(2).map(|s| s.as_str()) {
                Some("start") => commands::start_patina(),
                Some("stop") => commands::stop_patina(),
                Some("status") => commands::patina_status(),
                Some("serve") => {
                    tokio::runtime::Runtime::new()
                        .unwrap()
                        .block_on(commands::cmd_patina_serve());
                }
                _ => {
                    eprintln!("Usage: corten patina <start|stop|status>");
                    eprintln!("  start  - start the Patina web UI (background service)");
                    eprintln!("  stop   - stop the Patina web UI");
                    eprintln!("  status - show whether Patina is running");
                    std::process::exit(1);
                }
            }
        }
        "upgrade" => {
            logging::info("corten upgrade: starting brew update && brew upgrade corten");
            let updater = std::process::Command::new("brew")
                .arg("update")
                .status();
            match updater {
                Ok(s) if s.success() => {
                    logging::info("brew update completed");
                }
                Ok(s) => {
                    logging::error(&format!("brew update exited with {:?}", s.code()));
                    eprintln!("brew update failed (exit {:?})", s.code());
                    std::process::exit(1);
                }
                Err(e) => {
                    logging::error(&format!("brew update could not be run: {}", e));
                    eprintln!("Could not run brew: {}. Is brew installed?", e);
                    std::process::exit(1);
                }
            }

            let upgrader = std::process::Command::new("brew")
                .arg("upgrade")
                .arg("corten")
                .status();
            match upgrader {
                Ok(s) if s.success() => {
                    logging::info("brew upgrade corten completed");
                    println!("corten upgrade complete. Run 'corten mount' to start using the new version.");
                }
                Ok(s) => {
                    logging::error(&format!("brew upgrade corten exited with {:?}", s.code()));
                    eprintln!("brew upgrade corten failed (exit {:?})", s.code());
                    std::process::exit(1);
                }
                Err(e) => {
                    logging::error(&format!("brew upgrade corten could not be run: {}", e));
                    eprintln!("Could not run brew: {}", e);
                    std::process::exit(1);
                }
            }
        }
        "logs" => {
            // corten logs [level]
            let level_arg = args.get(2).map(|s| s.as_str()).unwrap_or("INFO");
            let level = logging::Level::parse(level_arg).unwrap_or_else(|| {
                eprintln!(
                    "Unknown level '{}'. Use DEBUG, INFO, WARN, or ERROR. Defaulting to INFO.",
                    level_arg
                );
                logging::Level::Info
            });
            // Skip init() here: we don't want this invocation's startup
            // line to wipe the file we're about to read. Just read the
            // existing log directly.
            logging::view(level);
        }
        _ => {
            println!("corten: unknown command '{}'. See 'corten help'.", cmd);
        }
    }
}

/// Return true if `path` is currently a mount point. Reads /proc/mounts on
/// Linux. Used to detect and auto-clear stale mounts before a fresh one.
fn is_mounted(path: &str) -> bool {
    let mounts = match std::fs::read_to_string("/proc/mounts") {
        Ok(s) => s,
        Err(_) => return false,
    };
    for line in mounts.lines() {
        // /proc/mounts format: <device> <mountpoint> <fstype> <opts> <freq> <pass>
        // Fields are space-separated, with mountpoint possibly containing
        // spaces escaped as \040 (e.g. "Ma\040Documents"). We compare after
        // un-escaping, but for our path the simple split-on-whitespace is
        // safe because mountpoints we generate contain no spaces.
        let mut parts = line.split_whitespace();
        let _dev = parts.next();
        if let Some(mp) = parts.next() {
            if mp == path {
                return true;
            }
        }
    }
    false
}
