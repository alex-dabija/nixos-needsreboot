use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

mod compare_nixos_modules;
mod version;

pub static OLD_SYSTEM_PATH: &str = "/run/booted-system";
pub static NEW_SYSTEM_PATH: &str = "/nix/var/nix/profiles/system";
pub static NIXOS_NEEDS_REBOOT: &str = "/var/run/reboot-required";

/// The kernel owns the `/proc/<pid>` directory by the uid of the process, so
/// this stays truthful in the minimal environment an activation script runs in.
/// Reading `$USER` instead meant callers had to set it just to avoid a panic.
///
/// This must follow the symlink, which `metadata` does and `symlink_metadata`
/// does not: `/proc/self` is itself owned by root no matter who is asking.
fn running_as_root() -> bool {
    fs::metadata("/proc/self")
        .map(|proc_self| proc_self.uid() == 0)
        .unwrap_or(false)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().collect();
    let dry_run = args.iter().any(|arg| arg == "--dry-run");

    if args.iter().any(|arg| arg == "--version") {
        println!("{}: v{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    if !dry_run && !running_as_root() {
        eprintln!("ERROR: please run this as root");
        eprintln!("HINT: use the '--dry-run' option");
        std::process::exit(1);
    }

    if !Path::new(NEW_SYSTEM_PATH).exists() {
        eprintln!("This binary is intended to run only on NixOS.");
        std::process::exit(1);
    }

    // A reboot we already flagged is still pending until the machine comes back
    // up: /var/run is a tmpfs, so the file only survives while the reason holds.
    if Path::new(NIXOS_NEEDS_REBOOT).exists() {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        handle.write_all(&fs::read(NIXOS_NEEDS_REBOOT)?)?;
        handle.flush()?;
        std::process::exit(2);
    }

    let old_system_id = fs::read_to_string(OLD_SYSTEM_PATH.to_string() + "/nixos-version")?;
    let new_system_id = fs::read_to_string(NEW_SYSTEM_PATH.to_string() + "/nixos-version")?;
    if old_system_id == new_system_id {
        eprintln!("DEBUG: you are using the latest NixOS generation, no need to reboot");
        return Ok(());
    }

    let reason = compare_nixos_modules::upgrades_available()?;
    if reason.is_empty() {
        eprintln!("DEBUG: no updates available, moar uptime!!!");
        return Ok(());
    }

    if dry_run {
        print!("{reason}");
    } else {
        fs::write(NIXOS_NEEDS_REBOOT, reason)?;
    }
    std::process::exit(2);
}
