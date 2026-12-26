"""Writes in a console that runs in a pseudo-terminal, to test its colors and completion."""
import fcntl, os, pty, re, select, signal, struct, subprocess, sys, termios, time
LUME = "../target/release/lume"
SETUP = """import http
struct Order
  id: Int
  total: Float
  def paid? -> Bool
    true
  end
end
enum Light
  Red
  Timed(s: Int)
end
orders = [Order.new(1, 2.5)]
ages = {"ana" => 31}
maybe: Int? = nil
"""
# What is written, and what Tab leaves: the rest of the word, or a list.
CASES = [
    ("orders.rev", "orders.reverse"),
    ("orders.group", "orders.group_by"),
    ("orders[0].", ["id", "paid?", "to_json", "to_row", "to_s", "total"]),
    ("orders.map { |o| o.tot", "orders.map { |o| o.total"),
    ("orders.each do |order| ord", ["order", "orders"]),
    ("orders.map(&.tot", "orders.map(&.total"),
    ('puts "total #{orders[0].tot', 'puts "total #{orders[0].total'),
    ('puts "a #{"b #{orders.siz', 'puts "a #{"b #{orders.size'),
    ("puts 1 if orders.empt", "puts 1 if orders.empty?"),
    ("(1..3).to_", ["to_a", "to_s"]),
    ("ages.val", "ages.values"),
    ("1.tim", "1.times"),
    ("Light.Ti", "Light.Timed"),
    ("Order.from_r", "Order.from_row"),
    ("File.rea", "File.read"),
    ("http.unk", "http.unk"),
    ("http.sni", "http.sniff"),
    ("Runtime.", "Runtime."),
    ("String.", "String."),
    ("orders.fl", "orders.flat_map"),
    ("[orders].flatt", "[orders].flatten"),
    ("maybe.", "maybe."),
    ("import mark", "import markdown"),
    (":ty", ":type"),
    (":type ages.val", ":type ages.values"),
    (":load console.t", ":load console.txt"),
    ("def f(x: String) -> Int; x.upca", "def f(x: String) -> Int; x.upcase"),
    ('puts "ord', 'puts "ord'),
    ("unknown.siz", "unknown.siz"),
    ("ñandú = 1; ña", "ñandú = 1; ñandú"),
]
CLEAR = "\x15"
COLOR = re.compile(r"\x1b\[[0-9;?]*[a-zA-Z]")


def start(**env):
    pid, tty = pty.fork()
    if pid == 0:
        os.environ.pop("NO_COLOR", None)
        os.environ.update(env)
        os.execv(LUME, [LUME, "repl"])
    return pid, tty


def read(tty, done, seconds=10):
    seen, end = b"", time.time() + seconds
    while time.time() < end:
        if select.select([tty], [], [], 0.05)[0]:
            seen += os.read(tty, 65536)
        elif done(seen.decode(errors="replace")):
            return seen.decode()
    sys.exit(f"no answer within {seconds} s, found:\n{seen.decode(errors='replace')!r}")


def prompt(seen):
    return re.search(r"(lume> |  \.\.\. )$", COLOR.sub("", seen).rstrip("\r"))


def result(seen, text, want):
    # Whatever is on the screen, the line is what the last prompt has.
    if isinstance(want, list):
        return seen.split("\n", 1)[-1].rsplit("lume> ", 1)[0].split()
    return seen.replace("\x07", "").split("lume> ")[-1].split("\r")[0] or text


def press(tty, keys, done):
    os.write(tty, keys.encode())
    read(tty, lambda s: done(COLOR.sub("", s).rstrip("\r")))


def ask(tty, line):
    os.write(tty, line.encode() + b"\r")
    return read(tty, lambda s: "\n" in s and prompt(s))


pid, tty = start(TERM="xterm")
try:
    read(tty, prompt)
    for line in SETUP.splitlines():
        ask(tty, line)
    for text, want in CASES:
        press(tty, text, lambda s: s.endswith(text))
        # When nothing changes, only a bell says that it has answered.
        press(tty, "\t\t", lambda s: result(s, text, want) == want and (want != text or "\x07" in s))
        press(tty, CLEAR, lambda s: s.endswith("lume> "))
    ask(tty, "def first(order: Order)")
    press(tty, "order.to\t\t", lambda s: re.search(r"to_json +to_row +to_s +total", s))
    press(tty, "tal\r", lambda s: s.endswith("... "))
    ask(tty, "end")
    seen = ask(tty, 'Order.new(7, 1.5) # new')
    for piece in ("\x1b[33mOrder\x1b[0m.new(\x1b[36m7", "\x1b[90m# new", "\x1b[90m=>\x1b[0m \x1b[33mOrder\x1b[0m(id: \x1b[36m7"):
        assert piece in seen, (piece, seen)
    seen = ask(tty, "nope")
    assert "\x1b[31merror:\x1b[0m line 1: unknown name 'nope'" in seen, seen
    order = "Order(id: 1, total: 2.5)"
    seen = COLOR.sub("", ask(tty, "(1..4).map { |i| orders[0] }"))
    assert "=> [\r\n" + ("  " + order + ",\r\n") * 4 + "]\r\n" in seen, seen
    fcntl.ioctl(tty, termios.TIOCSWINSZ, struct.pack("4H", 40, 200, 0, 0))
    seen = COLOR.sub("", ask(tty, "(1..4).map { |i| orders[0] }"))
    assert "=> [" + ", ".join([order] * 4) + "]\r\n" in seen, seen
finally:
    os.kill(pid, signal.SIGKILL)

for env in ({"TERM": "xterm", "NO_COLOR": "1"}, {"TERM": "dumb"}):
    pid, tty = start(**env)
    try:
        read(tty, prompt)
        seen = ask(tty, '["a" * 80]') + ask(tty, "nope")
        assert '=> [\r\n  "' + "a" * 80 + '",\r\n]' in seen and "error: line 1" in seen and not re.search(r"\x1b\[[0-9;]+m", seen), seen
    finally:
        os.kill(pid, signal.SIGKILL)
