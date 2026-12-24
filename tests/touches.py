"""What `lume touches` says of a program, its files and its packages."""
import os, subprocess, sys, tempfile
lume = os.path.abspath("../target/release/lume")
tmp = tempfile.TemporaryDirectory(prefix="lume-touches-")
os.chdir(tmp.name)
def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)
write("tool/lume.toml", '[package]\nname = "tool"\nversion = "1.0.0"\n')
write("tool/src/lib.lume", """import http
def quiet(n: Int) -> Int
  n + 1
end
def each(&block: Int -> Nil)
  yield 1
end
def never_used -> Int
  http.get("https://example.com").status
end
""")
write("app/lume.toml", '[package]\nname = "app"\nversion = "1.0.0"\n\n[dependencies]\ntool = { path = "../tool" }\n')
write("app/src/more.lume", """struct Log
  path: String

  def add(line: String)
    File.append(path, line)
  end
end
def ping(n: Int) -> Nil
  pong(n - 1) if n > 0
end
def pong(n: Int) -> Nil
  ping(n - 1)
  env("X")
end
""")
write("app/src/main.lume", """require "./more"
import process
import tool
def plain(n: Int) -> Int
  tool.quiet(n)
end
def later -> (Int -> String)
  ->(n: Int) { process.run(["true"]).output }
end
def in_a_block
  tool.each { |n| Log.new("a").add("b") }
end
def with_default(text: String = File.read("a"))
  puts text
end
with_default
""")
r = subprocess.run([lume, "touches"], cwd="app", capture_output=True, text=True)
want = """src/main.lume  the program  files (with_default(text))
src/main.lume:7  later  programs (process.run)
src/main.lume:10  in_a_block  files (Log.add)
src/main.lume:13  with_default(text)  files (File.read)
src/more.lume:4  Log.add  files (File.append)
src/more.lume:8  ping  environment (pong)
src/more.lume:11  pong  environment (env)
package tool  network
"""
if r.stdout + r.stderr != want:
    sys.exit(f"expected\n{want}\nfound\n{r.stdout + r.stderr}")
