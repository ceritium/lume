#!/bin/sh
# Runs the program that comes in the input, or formats it with `fmt`, with a limit of
# time and of output. It does NOT isolate it: only for your own machine.
lume=${LUME:-lume}
[ "$1" = fmt ] && exec "$lume" fmt - 2>&1
dir=$(mktemp -d) || exit 1
trap 'rm -rf "$dir"' EXIT
cd "$dir" && cat > main.lume
{ perl -e 'alarm 5; exec @ARGV' "$lume" run main.lume < /dev/null 2>&1
  [ $? -eq 142 ] && echo "error: it took more than 5 seconds"; } | head -c 65536
