//! Parsing and ordering of the version strings we pull out of a NixOS system
//! closure.
//!
//! Components are compared numerically. Comparing them as strings -- as this
//! did before -- orders "10" before "9", so a 6.9 -> 6.10 kernel bump reads as
//! a downgrade and no reboot is ever suggested for it.

use std::cmp::Ordering;
use std::path::Path;

#[derive(Debug)]
pub struct Version {
    release: Vec<u64>,
    /// `None` for a final release, `Some(n)` for an `-rcN` prerelease, which
    /// sorts before the release it leads up to.
    rc: Option<u64>,
}

impl Version {
    /// Parses `6.12.1`, `6.13.0-rc1`, `257.2`, and the like. Returns `None` if
    /// the leading dotted component is not purely numeric.
    pub fn parse(raw: &str) -> Option<Self> {
        let mut segments = raw.split('-');

        let release = segments
            .next()?
            .split('.')
            .map(|component| component.parse::<u64>().ok())
            .collect::<Option<Vec<u64>>>()?;
        if release.is_empty() {
            return None;
        }

        let rc = match segments.find_map(|segment| segment.strip_prefix("rc")) {
            Some(number) => Some(number.parse::<u64>().ok()?),
            None => None,
        };

        Some(Self { release, rc })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        // Absent trailing components are zero, so 6.12 == 6.12.0.
        let width = self.release.len().max(other.release.len());
        for i in 0..width {
            let ours = self.release.get(i).copied().unwrap_or(0);
            let theirs = other.release.get(i).copied().unwrap_or(0);
            match ours.cmp(&theirs) {
                Ordering::Equal => continue,
                unequal => return unequal,
            }
        }

        match (self.rc, other.rc) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(ours), Some(theirs)) => ours.cmp(&theirs),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// Derived on the fields these would disagree with Ord, which pads 6.12 out to
// 6.12.0 -- and Rust requires the two to agree.
impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

/// Whether moving from `old` to `new` is worth a reboot.
///
/// Anything strictly newer is. So is any change we cannot order confidently --
/// an unparsable string, or an unknown suffix such as a `-zen1` localversion
/// that leaves the numeric components equal. Staying on a stale kernel because
/// we failed to parse a version is worse than suggesting a needless reboot.
pub fn is_upgrade(old: &str, new: &str) -> bool {
    if old == new {
        return false;
    }

    match (Version::parse(old), Version::parse(new)) {
        (Some(old), Some(new)) => new >= old,
        _ => true,
    }
}

/// Pulls the version out of a `/nix/store` path:
/// `/nix/store/<hash>-systemd-257.2` -> `257.2`.
///
/// The first `-`-separated component of the basename is the store hash; the
/// version is everything from the first component after it that starts with a
/// digit, so `systemd-minimal-257.2` yields `257.2`, not `minimal-257.2`.
pub fn version_from_store_path(path: &str) -> Option<String> {
    let basename = Path::new(path).file_name()?.to_str()?;

    let mut components = basename.split('-');
    components.next()?; // the store hash

    let version = components
        .skip_while(|component| !component.starts_with(|c: char| c.is_ascii_digit()))
        .collect::<Vec<&str>>();

    if version.is_empty() {
        return None;
    }

    Some(version.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_components_numerically() {
        // The bug that started all this: lexically, "10" < "9".
        assert!(Version::parse("6.10").unwrap() > Version::parse("6.9").unwrap());
        assert!(Version::parse("6.12.10").unwrap() > Version::parse("6.12.9").unwrap());
        assert!(Version::parse("257.2").unwrap() > Version::parse("256.10").unwrap());
    }

    #[test]
    fn pads_missing_components_with_zero() {
        assert_eq!(Version::parse("6.12"), Version::parse("6.12.0"));
        assert!(Version::parse("6.12.1").unwrap() > Version::parse("6.12").unwrap());
    }

    #[test]
    fn release_candidates_precede_their_release() {
        assert!(Version::parse("6.13.0").unwrap() > Version::parse("6.13.0-rc1").unwrap());
        assert!(Version::parse("6.13.0-rc2").unwrap() > Version::parse("6.13.0-rc1").unwrap());
        assert!(Version::parse("6.13.0-rc1").unwrap() > Version::parse("6.12.9").unwrap());
    }

    #[test]
    fn rejects_non_numeric_versions() {
        assert_eq!(Version::parse("wat"), None);
        assert_eq!(Version::parse(""), None);
        assert_eq!(Version::parse("6.x.1"), None);
    }

    #[test]
    fn upgrades_are_worth_a_reboot() {
        assert!(is_upgrade("6.9", "6.10"));
        assert!(is_upgrade("6.12.1", "6.12.2"));
        assert!(is_upgrade("6.13.0-rc1", "6.13.0"));
        assert!(is_upgrade("256.10", "257.2"));
    }

    #[test]
    fn identical_versions_are_not() {
        assert!(!is_upgrade("6.12.1", "6.12.1"));
        assert!(!is_upgrade("257.2", "257.2"));
    }

    #[test]
    fn downgrades_are_not() {
        // Previously reported as an upgrade: the old code kept scanning past
        // the first differing component, so 12 -> 11 was ignored and the
        // trailing 1 -> 5 flagged a bogus upgrade.
        assert!(!is_upgrade("6.12.1", "6.11.5"));
        assert!(!is_upgrade("6.10", "6.9"));
        assert!(!is_upgrade("6.13.0", "6.13.0-rc1"));
    }

    #[test]
    fn unorderable_changes_are_treated_as_upgrades() {
        // Same numeric release, different kernel; we cannot rank the suffix, so
        // we err towards suggesting the reboot.
        assert!(is_upgrade("6.12.1", "6.12.1-zen1"));
        assert!(is_upgrade("6.12.1-hardened", "6.12.1-zen1"));
        assert!(is_upgrade("weird", "alsoweird"));
    }

    #[test]
    fn extracts_versions_from_store_paths() {
        let cases = [
            ("/nix/store/0000000000000000000000000000000a-systemd-257.2", "257.2"),
            (
                "/nix/store/0000000000000000000000000000000a-systemd-minimal-257.2",
                "257.2",
            ),
            ("/nix/store/0000000000000000000000000000000a-linux-6.12.1", "6.12.1"),
            (
                "/nix/store/0000000000000000000000000000000a-linux-6.13.0-rc1",
                "6.13.0-rc1",
            ),
        ];

        for (path, expected) in cases {
            assert_eq!(version_from_store_path(path).as_deref(), Some(expected), "path: {path}");
        }
    }

    #[test]
    fn rejects_store_paths_without_a_version() {
        assert_eq!(
            version_from_store_path("/nix/store/0000000000000000000000000000000a-systemd"),
            None
        );
        assert_eq!(version_from_store_path(""), None);
    }
}
