"""Two programs that change the same file at the same time, with `lock`."""
import os, subprocess, sys, tempfile
lume = os.path.abspath("../target/release/lume")
with tempfile.TemporaryDirectory(prefix="lume-locks-") as tmp:
    program, path = os.path.join(tmp, "count.lume"), os.path.join(tmp, "count")
    with open(program, "w") as f:
        f.write("""File.open(arguments[0], write: true) do |f|
  500.times do
    f.lock do
      n = f.read_at(0, 20).text || ""
      f.write_at(0, "#{(n.to_i || 0) + 1}".bytes)
    end
  end
end
""")
    running = [subprocess.Popen([lume, "run", program, path]) for _ in range(4)]
    if any([p.wait(60) for p in running]):
        sys.exit("a program failed")
    got = open(path).read()
    if got != "2000":
        sys.exit(f"4 programs that count to 500 gave {got}")
