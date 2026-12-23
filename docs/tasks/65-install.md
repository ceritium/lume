# 65. Install without building

Status: done

- [x] `install.sh` installs a release in `~/.local`, checks its sum, and replaces links
  instead of writing through them.
- [x] A tag `v*` builds the packages of Linux (x86-64 and ARM) and macOS (ARM), and
  publishes them.
- [x] `lume --version`.
- [x] `nix run github:ceritium/lume`, tried on macOS (ARM) and Linux (x86-64).
