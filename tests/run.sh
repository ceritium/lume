#!/bin/sh
# Runs every program both in memory and as a standalone binary, then the
# compile-time and run-time errors and a console session. A second pass at the
# same time uses the arena's debug mode, which exposes uses of freed memory.
cd "$(dirname "$0")" || exit 1
lume=../target/release/lume
tmp=$(mktemp -d)
bad=0
if [ -z "$LUME_ARENA_DEBUG" ]; then
  LUME_ARENA_DEBUG=1 ./run.sh > "$tmp/debug" 2>&1 &
  debug=$!
fi
check() { if diff "$2" "$3" > "$tmp/diff"; then echo "ok    $1"; else echo "FAIL  $1"; cat "$tmp/diff"; bad=1; fi; }
# In three groups at the same time, each with its own files.
programs() {
  bad=0
  tmp=$(mktemp -d "$tmp/XXXXXX")
  i=0
  for f in *.lume; do
    i=$((i + 1))
    [ $((i % 3)) = "$1" ] || continue
    n=${f%.lume}
    $lume run "$f" < /dev/null > "$tmp/got" 2>&1; check "$n (jit)" "$n.out" "$tmp/got"
    $lume build "$f" -o "$tmp/bin" && "$tmp/bin" < /dev/null > "$tmp/got" 2>&1; check "$n (binary)" "$n.out" "$tmp/got"
  done
  exit $bad
}
for group in 0 1 2; do
  (programs $group) > "$tmp/programs$group" 2>&1 &
  groups="$groups $!"
done
while IFS='~' read -r code want; do
  printf '%b\n' "$code" > "$tmp/e.lume"
  $lume run "$tmp/e.lume" < /dev/null > "$tmp/got" 2>&1
  if grep -qF -- "$want" "$tmp/got"; then echo "ok    $want"; else echo "FAIL  $code"; echo "  want: $want"; cat "$tmp/got"; bad=1; fi
done < errors.txt
# Templates that do not compile, with the line of each error.
while IFS='~' read -r code want; do
  printf '%b\n' "$code" > "$tmp/t.html.elume"
  echo 'puts render("t")' > "$tmp/e.lume"
  $lume run "$tmp/e.lume" < /dev/null > "$tmp/got" 2>&1
  if grep -qF -- "t.html.elume: line $want" "$tmp/got"; then echo "ok    $want"; else echo "FAIL  $code"; echo "  want: $want"; cat "$tmp/got"; bad=1; fi
done < templates.txt
$lume repl < console.txt > "$tmp/got" 2>&1; check "console" console.out "$tmp/got"
$lume < console.txt 2>&1 | head -1 > "$tmp/got"; echo "usage: lume repl                  open the console" > "$tmp/want"; check "help" "$tmp/want" "$tmp/got"
printf 'def half(n: Int) -> Int\n  n / 2\nend\nten = 10\nputs "loaded"\n' > "$tmp/c.lume"
echo 'half(ten)' | $lume repl "$tmp/c.lume" 2>&1 | tail -n +2 > "$tmp/got"
printf 'loaded\n=> 5\n' > "$tmp/want"; check "console with a file" "$tmp/want" "$tmp/got"
for t in fmt touches editor interrupt shutdown children dev png texts web client net mail ftp redis deflate zip databases site; do
  if python3 $t.py > "$tmp/got" 2>&1; then echo "ok    $t"; else echo "FAIL  $t"; cat "$tmp/got"; bad=1; fi
done
mkdir "$tmp/packages"
if $lume run tools/packages.lume "$(cd .. && pwd)/target/release/lume" "$tmp/packages" > "$tmp/got" 2>&1; then echo "ok    packages"; else echo "FAIL  packages"; cat "$tmp/got"; bad=1; fi
for p in packages/web packages/ar packages/i18n packages/mail packages/csv packages/zip packages/image tests/mvc examples/notes examples/blog; do
  # It has tables that the debug mode copies at each step, which takes minutes.
  [ "$p" = packages/image ] && [ -n "$LUME_ARENA_DEBUG" ] && continue
  if (cd "../$p" && DATABASE_URL=sqlite::memory: ../../target/release/lume test) > "$tmp/got" 2>&1; then echo "ok    $p"; else echo "FAIL  $p"; cat "$tmp/got"; bad=1; fi
done
for pid in $groups; do wait "$pid" || bad=1; done
cat "$tmp"/programs?
if [ -n "$debug" ]; then
  wait "$debug" || bad=1
  sed -E 's/^(ok   |FAIL )/& [arena debug]/' "$tmp/debug"
fi
rm -rf "$tmp"
exit $bad
