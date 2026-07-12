use std::{error::Error, fmt, fs, io, path::Path, path::PathBuf};
use strum::IntoEnumIterator;
use strum_macros::EnumIter;

use crate::version;
use crate::{NEW_SYSTEM_PATH, OLD_SYSTEM_PATH};

#[derive(EnumIter, Clone, Copy)]
enum ModuleType {
    LinuxKernel,
    Systemd,
    Initrd,
}

// for printing messages
impl fmt::Display for ModuleType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::LinuxKernel => write!(f, "Linux Kernel"),
            Self::Systemd => write!(f, "Systemd"),
            Self::Initrd => write!(f, "Initrd"),
        }
    }
}

impl ModuleType {
    /// Why this module needs a reboot, or `None` if it does not.
    fn reason(self, old_system: &Path, new_system: &Path) -> Result<Option<String>, Box<dyn Error>> {
        match self {
            Self::LinuxKernel => {
                let old = kernel_release(old_system)?;
                let new = kernel_release(new_system)?;
                Ok(version::is_upgrade(&old, &new).then(|| format!("{self} ({old} -> {new})")))
            }
            Self::Systemd => {
                let old = systemd_version(old_system)?;
                let new = systemd_version(new_system)?;
                Ok(version::is_upgrade(&old, &new).then(|| format!("{self} ({old} -> {new})")))
            }
            Self::Initrd => {
                let old = initrd_store_path(old_system)?;
                let new = initrd_store_path(new_system)?;
                Ok((old != new).then(|| format!("{self} (rebuilt)")))
            }
        }
    }
}

/// The store path a symlink in a system closure points at.
fn link_target(system: &Path, name: &str) -> io::Result<PathBuf> {
    fs::read_link(system.join(name))
}

/// The kernel image lives *inside* the kernel's store path
/// (`…-linux-7.1.3/bzImage`), so the store path is the image's parent.
fn kernel_store_dir(system: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let image = link_target(system, "kernel")?;
    image
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("kernel symlink has no parent directory: {}", image.display()).into())
}

/// The kernel release, as `uname -r` reports it.
///
/// Modern NixOS builds the modules as their own output and exposes it as
/// `kernel-modules`; the kernel output itself holds nothing but the image and
/// System.map. Older layouts kept `lib/modules` inside the kernel output, so
/// try that second, and fall back to the version in the store path name.
fn kernel_release(system: &Path) -> Result<String, Box<dyn Error>> {
    let modules_roots = [system.join("kernel-modules"), kernel_store_dir(system)?];

    for root in &modules_roots {
        if let Some(release) = sole_entry_name(&root.join("lib/modules"))? {
            return Ok(release);
        }
    }

    let store_dir = kernel_store_dir(system)?;
    let store_dir = store_dir.to_str().ok_or("kernel store path is not valid UTF-8")?;
    version::version_from_store_path(store_dir)
        .ok_or_else(|| format!("cannot determine the kernel version from {store_dir}").into())
}

fn systemd_version(system: &Path) -> Result<String, Box<dyn Error>> {
    let store_path = link_target(system, "systemd")?;
    let store_path = store_path.to_str().ok_or("systemd store path is not valid UTF-8")?;
    version::version_from_store_path(store_path)
        .ok_or_else(|| format!("cannot determine the systemd version from {store_path}").into())
}

/// The initrd carries no version we can order, so we compare the store path
/// itself: any change to it only takes effect on the next boot. `None` when the
/// system has no initrd (`boot.initrd.enable = false`).
fn initrd_store_path(system: &Path) -> Result<Option<String>, Box<dyn Error>> {
    match link_target(system, "initrd") {
        Ok(path) => Ok(Some(path.to_string_lossy().into_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The name of the single entry in `dir`, or `None` when `dir` does not exist.
/// Sorted, so a directory that somehow holds several stays deterministic.
fn sole_entry_name(dir: &Path) -> Result<Option<String>, Box<dyn Error>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };

    let mut names = entries
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<String>, Box<dyn Error>>>()?;
    names.sort();

    Ok(names.into_iter().next())
}

fn reasons_between(old_system: &Path, new_system: &Path) -> Result<String, Box<dyn Error>> {
    let mut reasons = Vec::new();

    for module in ModuleType::iter() {
        if let Some(reason) = module.reason(old_system, new_system)? {
            reasons.push(reason);
        }
    }

    if reasons.is_empty() {
        return Ok(String::new());
    }

    Ok(reasons.join("\n") + "\n")
}

pub fn upgrades_available() -> Result<String, Box<dyn Error>> {
    reasons_between(Path::new(OLD_SYSTEM_PATH), Path::new(NEW_SYSTEM_PATH))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const HASH: &str = "0000000000000000000000000000000a";

    /// A scratch directory holding a fake /nix/store and system closures.
    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);

            let root = std::env::temp_dir().join(format!("nixos-needsreboot-{}-{unique}", std::process::id()));
            fs::create_dir_all(root.join("store")).unwrap();

            Self { root }
        }

        fn store(&self, name: &str) -> PathBuf {
            self.root.join("store").join(format!("{HASH}-{name}"))
        }

        /// A system closure with the symlinks a booted NixOS system has: the
        /// kernel image inside its own output, the modules in a separate one.
        fn system(&self, name: &str, kernel: &str, systemd: &str, initrd: Option<&str>) -> PathBuf {
            let system = self.root.join(name);
            fs::create_dir_all(&system).unwrap();

            let kernel_out = self.store(&format!("linux-{kernel}"));
            fs::create_dir_all(&kernel_out).unwrap();
            fs::write(kernel_out.join("bzImage"), "").unwrap();
            symlink(kernel_out.join("bzImage"), system.join("kernel")).unwrap();

            let modules_out = self.store(&format!("linux-{kernel}-modules"));
            fs::create_dir_all(modules_out.join("lib/modules").join(kernel)).unwrap();
            symlink(&modules_out, system.join("kernel-modules")).unwrap();

            let systemd_out = self.store(&format!("systemd-{systemd}"));
            fs::create_dir_all(&systemd_out).unwrap();
            symlink(&systemd_out, system.join("systemd")).unwrap();

            if let Some(initrd) = initrd {
                let initrd_out = self.store(&format!("initrd-linux-{initrd}"));
                fs::create_dir_all(&initrd_out).unwrap();
                fs::write(initrd_out.join("initrd"), "").unwrap();
                symlink(initrd_out.join("initrd"), system.join("initrd")).unwrap();
            }

            system
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn reads_the_kernel_release_from_the_separate_modules_output() {
        // The regression that made this tool a silent no-op: the kernel output
        // holds only bzImage, so lib/modules has to come from kernel-modules.
        let fixture = Fixture::new();
        let system = fixture.system("booted", "7.1.3", "261", Some("7.1.3"));

        assert_eq!(kernel_release(&system).unwrap(), "7.1.3");
    }

    #[test]
    fn reads_the_kernel_release_from_the_legacy_in_kernel_layout() {
        let fixture = Fixture::new();
        let system = fixture.system("booted", "6.6.1", "255", None);
        fs::remove_file(system.join("kernel-modules")).unwrap();
        fs::create_dir_all(fixture.store("linux-6.6.1").join("lib/modules/6.6.1")).unwrap();

        assert_eq!(kernel_release(&system).unwrap(), "6.6.1");
    }

    #[test]
    fn reads_the_systemd_version() {
        let fixture = Fixture::new();
        let system = fixture.system("booted", "7.1.3", "261", None);

        assert_eq!(systemd_version(&system).unwrap(), "261");
    }

    #[test]
    fn an_unchanged_system_needs_no_reboot() {
        let fixture = Fixture::new();
        let booted = fixture.system("booted", "7.1.3", "261", Some("7.1.3"));
        let next = fixture.system("next", "7.1.3", "261", Some("7.1.3"));

        assert_eq!(reasons_between(&booted, &next).unwrap(), "");
    }

    #[test]
    fn a_kernel_bump_across_a_decimal_boundary_needs_a_reboot() {
        // 6.9 -> 6.10 -- string ordering used to call this a downgrade.
        let fixture = Fixture::new();
        let booted = fixture.system("booted", "6.9", "261", None);
        let next = fixture.system("next", "6.10", "261", None);

        assert_eq!(reasons_between(&booted, &next).unwrap(), "Linux Kernel (6.9 -> 6.10)\n");
    }

    #[test]
    fn every_changed_module_is_reported_not_just_the_first() {
        let fixture = Fixture::new();
        let booted = fixture.system("booted", "7.1.3", "260", Some("7.1.3"));
        let next = fixture.system("next", "7.2.0", "261", Some("7.2.0"));

        assert_eq!(
            reasons_between(&booted, &next).unwrap(),
            "Linux Kernel (7.1.3 -> 7.2.0)\nSystemd (260 -> 261)\nInitrd (rebuilt)\n"
        );
    }

    #[test]
    fn an_initrd_only_change_needs_a_reboot() {
        // Adding boot.initrd.availableKernelModules rebuilds only the initrd.
        let fixture = Fixture::new();
        let booted = fixture.system("booted", "7.1.3", "261", Some("7.1.3"));
        let next = fixture.system("next", "7.1.3", "261", Some("7.1.3-extra"));

        assert_eq!(reasons_between(&booted, &next).unwrap(), "Initrd (rebuilt)\n");
    }

    #[test]
    fn a_downgrade_needs_no_reboot() {
        let fixture = Fixture::new();
        let booted = fixture.system("booted", "6.12.1", "261", None);
        let next = fixture.system("next", "6.11.5", "261", None);

        assert_eq!(reasons_between(&booted, &next).unwrap(), "");
    }

    #[test]
    fn a_system_without_an_initrd_is_handled() {
        let fixture = Fixture::new();
        let booted = fixture.system("booted", "7.1.3", "261", None);
        let next = fixture.system("next", "7.1.3", "261", None);

        assert_eq!(reasons_between(&booted, &next).unwrap(), "");
    }
}
