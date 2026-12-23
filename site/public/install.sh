#!/bin/sh
# Installs Lume in ~/.local: bin/lume and lib/liblume_client.a, which `lume build` links.
#   LUME_PREFIX   another folder
#   LUME_VERSION  a version, such as v0.1.0, instead of the last one
#   LUME_FROM     a folder with the packages, instead of GitHub
set -eu

fail() {
  echo "error: $1" >&2
  exit 1
}

main() {
  case "$(uname -s) $(uname -m)" in
    "Darwin arm64") name=macos-aarch64 ;;
    "Linux x86_64") name=linux-x86_64 ;;
    "Linux aarch64") name=linux-aarch64 ;;
    *) fail "there is no package for $(uname -s) $(uname -m): build it from https://github.com/ceritium/lume" ;;
  esac
  prefix=${LUME_PREFIX:-$HOME/.local}
  file=lume-$name.tar.gz
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT

  if [ -n "${LUME_FROM:-}" ]; then
    cp "$LUME_FROM/$file" "$tmp/"
  else
    releases=https://github.com/ceritium/lume/releases
    if [ -n "${LUME_VERSION:-}" ]; then from=$releases/download/$LUME_VERSION; else from=$releases/latest/download; fi
    echo "Downloading $file"
    curl -fsSL --proto '=https' -o "$tmp/$file" "$from/$file" || fail "cannot download $from/$file"
    curl -fsSL --proto '=https' -o "$tmp/SHA256SUMS" "$from/SHA256SUMS" || fail "cannot download $from/SHA256SUMS"
    grep " $file\$" "$tmp/SHA256SUMS" > "$tmp/sum" || fail "$file is not in SHA256SUMS"
    if command -v sha256sum > /dev/null; then check="sha256sum -c"; else check="shasum -a 256 -c"; fi
    (cd "$tmp" && $check sum > /dev/null) || fail "$file is not what SHA256SUMS says"
  fi
  tar -xzf "$tmp/$file" -C "$tmp"
  mkdir -p "$prefix/bin" "$prefix/lib"
  # Moving does not write through a link, nor over a program that runs.
  for part in lib/liblume_client.a bin/lume; do
    cp "$tmp/$part" "$prefix/$part.new"
    mv -f "$prefix/$part.new" "$prefix/$part"
  done

  echo "Installed $prefix/bin/lume"
  case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) echo "Add $prefix/bin to your PATH to use it." ;;
  esac
  command -v cc > /dev/null || echo "\`lume build\` also needs a C compiler, for example that of the package gcc."
}
main
