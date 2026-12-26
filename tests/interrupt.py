"""Presses Ctrl+C in a console that runs in a pseudo-terminal."""
import os, pty, re, select, signal, sys, time
LUME = "../target/release/lume"
SETUP = [
    'names = ["n#{1}", "n#{2}"]',
    "import http; def fib(n: Int) -> Int; return n if n < 2; fib(n - 1) + fib(n - 2); end",
]
# The second loop of a line matters: it must not reuse the flag read by the first.
CASES = {
    "while": 'puts "g" + "o"; while true; end',
    "second loop": 'puts "g" + "o"; i = 0; while i < 9; i += 1; end; while true; end',
    "each": 'puts "g" + "o"; (1..1_000_000_000_000).each { |i| i }',
    "recursion": 'puts "g" + "o"; fib(60)',
    "par_map": 'puts "g" + "o"; (1..100).par_map { |i| while true; end; i }',
    "server": 'puts "g" + "o"; http.serve(0) { |r| http.text(r.path) }',
    "replaced value": 'puts "g" + "o"; while true; names[0] = "changed"; names = ["other #{1}", "m#{2}"]; end',
}
pid, tty = pty.fork()
if pid == 0:
    os.environ["TERM"] = "dumb"
    os.execv(LUME, [LUME, "repl"])
def read_until(pattern, seconds):
    seen, end = "", time.time() + seconds
    while time.time() < end:
        if select.select([tty], [], [], 0.05)[0]:
            seen += os.read(tty, 65536).decode(errors="replace")
        if re.search(pattern, seen):
            return
    sys.exit(f"expected {pattern!r} within {seconds} s, found:\n{seen}")
def send(line):
    os.write(tty, line.encode() + b"\r")
try:
    read_until("lume> ", 10)
    for line in SETUP:
        send(line)
        read_until(r"=> [^\n]*\n[^\n]*lume> ", 10)
    for name, line in CASES.items():
        send(line)
        read_until(r"\ngo\r?\n", 10)
        time.sleep(0.2)
        start = time.time()
        os.write(tty, b"\x03")
        read_until(r"error: line 1: interrupted\r?\n[^\n]*lume> ", 1)
        print(f"{name}: {time.time() - start:.3f} s")
        send("names.size")
        read_until(r"=> 2\r?\n[^\n]*lume> ", 5)
    send("names[1]")
    read_until('=> "m2"', 5)
finally:
    os.kill(pid, signal.SIGKILL)
