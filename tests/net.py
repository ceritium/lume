"""Connections of the package `net`: plain, with TLS from the start or later, and
servers that close, wait or send what they should not."""
import os, shutil, socket, ssl, subprocess, sys, tempfile, threading, time
lume = os.path.abspath("../target/release/lume")
tmp = tempfile.mkdtemp(prefix="lume-net-")
os.chdir(tmp)
def openssl(*args):
    subprocess.run(["openssl", *args], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
with open("ca.cnf", "w") as f:
    f.write("[req]\ndistinguished_name=dn\nx509_extensions=ca\nprompt=no\n[dn]\nCN=Lume test\n[ca]\nbasicConstraints=critical,CA:TRUE\n"
            "[leaf]\nbasicConstraints=CA:FALSE\nsubjectAltName=DNS:localhost\n")
openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "2", "-config", "ca.cnf")
openssl("req", "-newkey", "rsa:2048", "-nodes", "-keyout", "leaf.key", "-out", "leaf.csr", "-config", "ca.cnf")
openssl("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "leaf.pem", "-days", "2", "-extfile", "ca.cnf", "-extensions", "leaf")
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain("leaf.pem", "leaf.key")
ends = []
def talk(s, tls):
    try:
        if tls:
            s = context.wrap_socket(s, server_side=True)
        f = s.makefile("rb")
        while line := f.readline():
            word, _, rest = line.strip().partition(b" ")
            if word == b"echo":
                s.sendall(rest + b"\r\n")
            elif word == b"bytes":
                s.sendall(bytes(range(256)) * int(rest))
            elif word == b"cut":
                s.sendall(b"half")
                break
            elif word == b"drip":
                for _ in range(6):
                    s.sendall(b".")
                    time.sleep(0.25)
                break
            elif word == b"latin":
                s.sendall(b"a\xf1o\r\n")
            elif word == b"slow":
                time.sleep(3)
            elif word in (b"tls", b"early"):
                s.sendall(b"go\r\n" + (b"injected\r\n" if word == b"early" else b""))
                s = context.wrap_socket(s, server_side=True)
                f = s.makefile("rb")
        ends.append("closed" if not line else "cut")
        if isinstance(s, ssl.SSLSocket):
            s.unwrap()
    except OSError:
        pass
    finally:
        s.close()
def serve(tls):
    listener = socket.create_server(("127.0.0.1", 0), backlog=64)
    def loop():
        while True:
            threading.Thread(target=talk, args=(listener.accept()[0], tls), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return listener.getsockname()[1]
plain, secure = serve(False), serve(True)
# Nothing listens there, and no other test can take it, as it happens with those that are free.
free = 1
with open("net.lume", "w") as f:
    f.write('''import net
plain = arguments[0].to_i || 0
secure = arguments[1].to_i || 0
free = arguments[2].to_i || 0
def try(what: String, &block: -> String)
  begin
    puts "#{what}: #{yield}"
  rescue => e
    puts "#{what}: error #{e.replace(":#{arguments[1]}", ":PORT").replace(":#{arguments[2]}", ":PORT")}"
  end
end
def ask(c: net.Connection, text: String) -> String
  c.write_text(text + "\\n")
  c.read_line || "nothing"
end
try("plain") { net.open("localhost", plain) { |c| ask(c, "echo one") + ask(c, "echo ñ two") } }
try("tls") { net.open("localhost", secure, tls: true) { |c| ask(c, "echo one") } }
try("later") do
  net.open("localhost", plain) do |c|
    before = ask(c, "tls")
    c.secure
    "#{before} #{ask(c, "echo now")}"
  end
end
try("injected") do
  net.open("localhost", plain) do |c|
    ask(c, "early")
    c.secure
    ask(c, "echo now")
  end
end
try("bytes") do
  net.open("localhost", secure, tls: true) do |c|
    c.write_text("bytes 1000\\n")
    data = c.read_bytes(256_000)
    "#{data.size} #{data[255_999]} #{ask(c, "echo after")}"
  end
end
try("all") { net.open("localhost", plain) { |c|
  c.write_text("cut\\n")
  "#{c.read_all} #{c.read.size}"
} }
try("cut line") { net.open("localhost", plain) { |c| ask(c, "cut") } }
try("cut bytes") { net.open("localhost", plain) { |c|
  c.write_text("cut\\n")
  "#{c.read_bytes(10)}"
} }
try("long line") { net.open("localhost", plain) { |c|
  c.write_text("echo too long\\n")
  c.read_line(max: 5) || ""
} }
try("slow") { net.open("localhost", plain, timeout: 0.4) { |c| ask(c, "slow") } }
try("drip") { net.open("localhost", plain, timeout: 1.0) { |c|
  c.write_text("drip\n")
  "#{c.read_all}"
} }
try("latin") { net.open("localhost", plain) { |c| "#{ask(c, "latin")} #{c.address}" } }
try("another name") { net.open("127.0.0.1", secure, tls: true) { |c| "" } }
try("nobody") { net.open("127.0.0.1", free) { |c| "" } }
try("port") { net.open("localhost", 70_000) { |c| "" } }
c = net.connect("localhost", plain)
c.close
try("closed") { ask(c, "echo x") }
puts (1..60).par_map { |i| net.open("localhost", if i % 2 == 0 then plain else secure end, tls: i % 2 == 1) { |c| ask(c, "echo #{i}") } }.join(" ").split(" ").size
''')
WANT = '''plain: oneñ two
tls: one
later: go now
injected: error the server sent data before TLS
bytes: 256000 255 after
all: Bytes(4: 68 61 6c 66) 0
cut line: error the connection closed before the end
cut bytes: error the connection closed before the end
long line: error there are more than 5 bytes
slow: error it took too long
drip: Bytes(6: 2e 2e 2e 2e 2e 2e)
latin: a�o 127.0.0.1
nobody: error 127.0.0.1:PORT: connection refused
port: error 70000 is not a port
closed: error this connection is closed
60
'''
subprocess.run([lume, "build", "net.lume", "-o", "net"], check=True)
bad = 0
for command in [[lume, "run", "net.lume"], ["./net"]]:
    p = subprocess.run(command + [str(plain), str(secure), str(free)], capture_output=True, text=True, env={**os.environ, "SSL_CERT_FILE": "ca.pem"}, timeout=60)
    lines = (p.stdout + p.stderr).splitlines(True)
    name = [l for l in lines if l.startswith("another name")]
    got = "".join(l for l in lines if l not in name)
    if got != WANT or len(name) != 1 or "error 127.0.0.1:PORT: invalid peer certificate" not in name[0]:
        bad = 1
        print(command, "got:", "".join(lines), sep="\n")
os.chdir("/")
shutil.rmtree(tmp)
sys.exit(bad)
