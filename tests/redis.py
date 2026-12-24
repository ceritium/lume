"""The package `redis` with a real server, if there is one in this machine."""
import os, shutil, socket, subprocess, sys, tempfile, time
server = shutil.which("redis-server") or shutil.which("valkey-server")
if not server:
    print("skipped: there is no redis-server")
    sys.exit()
root = os.path.abspath("..")
tmp = tempfile.TemporaryDirectory(prefix="lume-redis-")
os.chdir(tmp.name)
with socket.create_server(("127.0.0.1", 0)) as s:
    port = s.getsockname()[1]
os.makedirs("src")
with open("lume.toml", "w") as f:
    f.write(f'[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\nredis = {{ path = "{root}/packages/redis" }}\n')
with open("src/main.lume", "w") as f:
    f.write('''import redis
def fails(&block: -> Nil)
  begin
    yield
    puts "nothing failed"
  rescue => e
    puts e
  end
end
port = arguments[0].to_i || 0
redis.open(port: port, password: "sécret", database: 2) do |r|
  puts r.get("none") == nil
  r.set("a b", "ñ\\r\\nx")
  puts r.get("a b") == "ñ\\r\\nx"
  r.set("soon", "x", seconds: 100)
  puts redis.number(r.command("TTL", "soon")) > 90
  all = (0..255).to_a.to_bytes
  r.set_bytes("bytes", all)
  puts r.get_bytes("bytes") == all
  fails { r.get("bytes") }
  puts "#{r.increment("n")} #{r.increment("n", by: 5)} #{r.exists?("n")} #{r.delete("n")} #{r.delete("n")}"
  puts "#{r.push("l", "1")} #{r.push("l", "2")} #{r.list("l")} #{r.shift("l")} #{r.shift("l", seconds: 1)} #{r.shift("l") == nil} #{r.shift("l", seconds: 1) == nil}"
  r.set_field("h", "x", "1")
  r.set_field("h", "y", "2")
  puts r.fields("h")
  puts r.command("PING")
  puts r.ask((1..1000).map { |i| ["INCR", "many"] })[-1]
  puts r.transaction([["SET", "t", "1"], ["INCR", "t"]])
  fails { r.transaction([["SET", "t", "9"], ["NOPE"]]) }
  puts r.get("t") || ""
  fails { r.command("INCR", "a b") }
  puts r.command("EVAL", "return {1, {'a', false}}", "0")
end
fails { redis.open(port: port) { |r| r.get("a") } }
fails { redis.open(port: port, password: "no") { |r| r.get("a") } }
''')
redis = subprocess.Popen([server, "--port", str(port), "--bind", "127.0.0.1", "--requirepass", "sécret", "--save", "", "--dir", tmp.name], stdout=subprocess.DEVNULL)
try:
    for _ in range(100):
        try:
            socket.create_connection(("127.0.0.1", port)).close()
            break
        except OSError:
            time.sleep(0.05)
    r = subprocess.run([root + "/target/release/lume", "run", str(port)], capture_output=True, text=True, timeout=60)
finally:
    redis.kill()
    redis.wait()
want = '''true
true
true
true
this value of Redis is not text: use get_bytes
1 6 true true false
1 2 ["1", "2"] 1 2 true true
{"x" => "1", "y" => "2"}
Text(value: Bytes(4: 50 4f 4e 47))
Number(value: 1000)
[Text(value: Bytes(2: 4f 4b)), Number(value: 2)]
Redis: ERR unknown command 'NOPE', with args beginning with: 
2
Redis: ERR value is not an integer or out of range
List(items: [Number(value: 1), List(items: [Text(value: Bytes(1: 61)), Nothing])])
Redis: NOAUTH Authentication required.
'''
found = r.stdout + r.stderr
if not found.startswith(want) or "WRONGPASS" not in found[len(want):]:
    sys.exit(f"expected\n{want}\nfound\n{found}")
