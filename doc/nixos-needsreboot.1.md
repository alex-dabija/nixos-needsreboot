---
title: NIXOS-NEEDSREBOOT
section: 1
header: nixos-needsreboot Manual
footer: nixos-needsreboot
---

# NAME

nixos-needsreboot - Determine if you need to reboot your NixOS machine

# SYNOPSIS

**nixos-needsreboot** [**--dry-run**] [**--version**]

# DESCRIPTION

**nixos-needsreboot** compares the system you are currently booted into against
the system you have most recently activated, and reports the changes that only
a reboot can apply.

The booted system is **/run/booted-system**; the newly activated one is
**/nix/var/nix/profiles/system**, which **nixos-rebuild**(8) updates before it
runs the activation scripts. The modules listed under **MODULES** are compared,
and every one that changed becomes a line of the reason text. The NixOS version
plays no part: it stays the same when only the configuration changed.

When a reboot is needed, the reason text is written to
**/var/run/reboot-required** and the program exits **2**. That path is on a
tmpfs, so rebooting clears the flag on its own. If the file is already present
its contents are printed and the exit status is **2** again, without recomputing
anything: the pending reboot has not happened yet.

Run it from a NixOS activation script to raise the flag after each switch, and
have a status bar watch **/var/run/reboot-required** to surface it.

# MODULES

**Linux Kernel**
:   The kernel release, as **uname -r**(1) reports it, read from the
    **kernel-modules** output of the system closure. A reboot is suggested only
    when the new release is strictly newer; versions are ordered numerically, so
    6.10 correctly outranks 6.9. A release candidate sorts before the release it
    leads up to, so 6.13.0-rc1 precedes 6.13.0.

**Systemd**
:   The systemd version, taken from the store path the **systemd** symlink
    resolves to, and ordered the same way.

**Initrd**
:   The store path the **initrd** symlink resolves to. An initrd carries no
    version that can be ordered, so any change at all is reported: an initrd
    only takes effect on the next boot. Systems built with
    **boot.initrd.enable = false** have no initrd and are skipped.

Two versions that differ but cannot be ordered -- an unparsable string, or a
localversion suffix such as **-zen1** that leaves the numeric components equal
-- are reported as needing a reboot. Staying on a stale kernel because a version
failed to parse is worse than suggesting a reboot that turns out to be
unnecessary.

# OPTIONS

**--dry-run**
:   Print the reason text to standard output instead of writing
    **/var/run/reboot-required**. This is the only mode that does not require
    root.

**--version**
:   Print the program name and version, then exit **0**.

# EXIT STATUS

**0**
:   No reboot is needed.

**2**
:   A reboot is needed. The reason text has been written to
    **/var/run/reboot-required**, or printed to standard output under
    **--dry-run**.

**1**
:   An error occurred: the program was run as a non-root user without
    **--dry-run**, it was run somewhere that is not NixOS, or one of the two
    systems could not be read. Whether a reboot is needed is not known.

# FILES

**/var/run/reboot-required**
:   Written when a reboot is needed; holds one reason per line. On a tmpfs, so a
    reboot clears it.

**/run/booted-system**
:   The system closure the machine booted into.

**/nix/var/nix/profiles/system**
:   The most recently activated system closure.

# EXAMPLES

Ask whether a reboot is pending, without touching anything:

    nixos-needsreboot --dry-run

Raise the flag from a NixOS activation script. The exit status of **2** is not a
failure; any other is, and fails the activation script. At boot, activation runs
before **/run/booted-system** exists and there is nothing to compare:

    system.activationScripts.needsReboot = ''
      if [ -e /run/booted-system ]; then
        rc=0
        ${pkgs.nixos-needsreboot}/bin/nixos-needsreboot || rc=$?
        [ "$rc" -eq 0 ] || [ "$rc" -eq 2 ] || (exit "$rc")
      fi
    '';

Show the pending reason, if any, in a shell prompt or status bar:

    cat /var/run/reboot-required 2>/dev/null

# SEE ALSO

**nixos-rebuild**(8), **uname**(1)

# AUTHORS

Originally written by Pratham Patel. Maintained in this fork by Alex Dabija.
