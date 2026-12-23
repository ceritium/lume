"""What a program does with SIGTERM: a server answers what it has and ends, a loop
can ask, and the rest end at once."""
import http.client, os, signal, subprocess, sys, tempfile, time
LUME = "../target/release/lume"
tmp = tempfile.TemporaryDirectory(prefix="lume-shutdown-")
def path(name): return os.path.join(tmp.name, name)
def program(name, text):
    with open(path(name + ".lume"), "w") as f:
        f.write(text)
    subprocess.run([LUME, "build", path(name + ".lume"), "-o", path(name)], check=True)
    return [[LUME, "run", path(name + ".lume")], [path(name)]]
def start(command): return subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
def expect(what, got, want):
    if got != want:
        sys.exit(f"{what}: {got!r}, not {want!r}")
server = program("server", """
import http
http.serve(0) do |req|
  sleep(1.0) if req.path == "/slow"
  http.text("done")
end
puts "after"
""")
loop = program("loop", """
import process
puts "ready #{process.stopping?}"
while !process.stopping?
  sleep(0.05)
end
puts "last job"
sleep(1.0)
puts "end"
""")
plain = program("plain", 'puts "ready"\nsleep(30.0)\n')
for command in server:
    p = start(command)
    port = int(p.stdout.readline().rsplit(":", 1)[1])
    idle = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    idle.request("GET", "/")
    expect("before", idle.getresponse().read(), b"done")
    slow = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    slow.request("GET", "/slow")
    time.sleep(0.3)
    p.send_signal(signal.SIGTERM)
    answer = slow.getresponse()
    expect("a request that was running", (answer.status, answer.read()), (200, b"done"))
    expect("connection", answer.getheader("connection"), "close")
    expect("after serving", (p.communicate(timeout=5)[0], p.returncode), ("after\n", 0))
for command in loop:
    p = start(command)
    expect("asking", p.stdout.readline(), "ready false\n")
    p.send_signal(signal.SIGTERM)
    expect("the loop ends", (p.communicate(timeout=5)[0], p.returncode), ("last job\nend\n", 0))
    p = start(command)
    p.stdout.readline()
    p.send_signal(signal.SIGTERM)
    p.stdout.readline()
    p.send_signal(signal.SIGTERM)
    expect("a second signal", (p.communicate(timeout=5)[0], p.returncode), ("", -signal.SIGTERM))
for command in plain:
    p = start(command)
    p.stdout.readline()
    p.send_signal(signal.SIGTERM)
    expect("without asking", (p.communicate(timeout=5)[0], p.returncode), ("", -signal.SIGTERM))
