# nixos-needsreboot

Checks if you should reboot your NixOS machine in case an upgrade brought in
some new goodies. :)

This is a fork of [thefossguy/nixos-needsreboot][upstream]. See [Fork
changes](#fork-changes) for what differs.

[upstream]: https://github.com/thefossguy/nixos-needsreboot

## What it does

It compares the system you booted into (`/run/booted-system`) against the one
you most recently activated (`/nix/var/nix/profiles/system`) and reports what
changed in a way only a reboot can apply: the kernel, systemd, or the initrd.

When a reboot is needed it writes the reasons to `/var/run/reboot-required` and
exits `2`. That path is on a tmpfs, so a reboot clears the flag by itself.

```console
$ nixos-needsreboot --dry-run
Linux Kernel (7.1.3 -> 7.2.0)
Initrd (rebuilt)
```

See `man 1 nixos-needsreboot` (or [doc/nixos-needsreboot.1.md](doc/nixos-needsreboot.1.md))
for the full behaviour, including how versions are ordered and what each exit
status means.

## Usage as a flake

Add it to your `flake.nix` and take the package from the overlay:

```nix
{
  inputs.nixos-needsreboot.url = "github:alex-dabija/nixos-needsreboot";

  outputs = { self, nixpkgs, nixos-needsreboot }: {
    # …
    nixpkgs.overlays = [ nixos-needsreboot.overlays.default ];
  };
}
```

Then raise the flag after each switch. The exit status of `2` means "reboot
needed", not "failure"; any other non-zero status is a failed check. At boot,
activation runs before `/run/booted-system` exists, so there is nothing to
compare:

```nix
system.activationScripts.needsReboot = ''
  if [ -e /run/booted-system ]; then
    rc=0
    ${pkgs.nixos-needsreboot}/bin/nixos-needsreboot || rc=$?
    [ "$rc" -eq 0 ] || [ "$rc" -eq 2 ] || (exit "$rc")
  fi
'';
```

`packages.${system}.default` is exposed as well, if you would rather not use the
overlay.

## Fork changes

Upstream is unmaintained and, on a current NixOS, does not work at all.

- **It was a silent no-op.** It read the kernel release from
  `<kernel-store-path>/lib/modules`, but NixOS now builds the modules as their
  own output — the kernel output holds nothing but `bzImage` and `System.map`.
  So it failed with `ENOENT` and exited `1` before ever writing the flag. The
  release now comes from the `kernel-modules` output, falling back to the old
  layout.
- **Versions are compared numerically.** They used to be compared as strings,
  which orders `"10"` before `"9"` — so a 6.9 → 6.10 kernel bump read as a
  downgrade and never suggested a reboot. The same bug reported real downgrades
  as upgrades.
- **Every reason is reported**, not just the first. A switch that bumps both the
  kernel and systemd now lists both.
- **The initrd is compared too.** An initrd-only change (adding a
  `boot.initrd.availableKernelModules` entry, say) needs a reboot and used to go
  unnoticed.
- **A change of configuration alone is seen.** It used to stop when both systems
  carried the same NixOS version, which names the nixpkgs revision only. So
  switching to another kernel, or changing the initrd, without updating nixpkgs
  went unnoticed.
- **Root is detected by uid**, not by reading `$USER`. Reading `$USER` panicked
  when it was unset, which forced callers to invoke the binary as
  `USER=root nixos-needsreboot` from activation scripts, where the environment is
  minimal.

## Development

The build system is [nix-dev][nix-dev]'s `mkRustModule`: flake-parts, crane, and
a dev container.

[nix-dev]: https://git.tools.kbee.xyz/alex/nix-dev

```console
$ nix develop      # dev shell (drops you into the dev container)
$ nix build        # build the package
$ nix flake check  # clippy, rustfmt, and the test suite
```

`make help` lists the targets; they run inside the dev container automatically.

| Target | Does |
|--------|------|
| `make build` | `cargo build` |
| `make test` | `cargo nextest run` (set `COVERAGE=1` for a coverage report) |
| `make check` | clippy and doc tests |
| `make fmt` | format the Nix files |
| `make lint` | run smelt |
| `make clean` | `cargo clean` |
