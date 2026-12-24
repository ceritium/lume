"""Requests from programs to a server, also with TLS and with answers that are
wrong or cut short."""
import gzip, hashlib, os, shutil, socket, ssl, subprocess, sys, tempfile, threading, time
lume = os.path.abspath("../target/release/lume")
tmp = tempfile.mkdtemp(prefix="lume-client-")
os.chdir(tmp)
def openssl(*args):
    subprocess.run(["openssl", *args], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
with open("ca.cnf", "w") as f:
    f.write("[req]\ndistinguished_name=dn\nx509_extensions=ca\nprompt=no\n[dn]\nCN=Lume test\n[ca]\nbasicConstraints=critical,CA:TRUE\n"
            "[leaf]\nbasicConstraints=CA:FALSE\nsubjectAltName=DNS:localhost\n")
openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "2", "-config", "ca.cnf")
openssl("req", "-newkey", "rsa:2048", "-nodes", "-keyout", "leaf.key", "-out", "leaf.csr", "-config", "ca.cnf")
openssl("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "leaf.pem", "-days", "2", "-extfile", "ca.cnf", "-extensions", "leaf")
PHOTO = bytes(range(256)) * 4000
ZIPPED = gzip.compress("ñandú ".encode() * 1000)
ANSWERS = {
    "/chunked": b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n5;x=1\r\n\xc3\xb1def\r\n0\r\n\r\n",
    "/headers": b"HTTP/1.1 103 Early Hints\r\nLink: x\r\n\r\nHTTP/1.1 404 Not Found\r\nX-A: 1\r\nx-a: 2\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nContent-Length: 0\r\n\r\n",
    "/moved": b"HTTP/1.1 302 Found\r\nLocation: /echo\r\nContent-Length: 0\r\n\r\n",
    "/until-close": b"HTTP/1.0 200 OK\r\n\r\nall of it",
    "/photo": b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(PHOTO) + PHOTO,
    "/gzip": b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: %d\r\n\r\n" % len(ZIPPED) + ZIPPED,
    "/gzip-photo": b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\n" + gzip.compress(PHOTO),
    "/bad-gzip": b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 4\r\n\r\nabcd",
    "/missing-photo": b"HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\nnope",
    "/cut": b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc",
    "/cut-chunk": b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nabc",
    "/nonsense": b"hello\r\n\r\n",
    "/endless-head": b"HTTP/1.1 200 OK\r\nX: " + b"a" * 100_000,
    "/head": b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n",
}
def answer(s, context):
    try:
        if context:
            s = context.wrap_socket(s, server_side=True)
        data = b""
        while b"\r\n\r\n" not in data:
            part = s.recv(65536)
            if not part:
                return
            data += part
        head, _, body = data.partition(b"\r\n\r\n")
        size = next((int(l.split(b":")[1]) for l in head.split(b"\r\n") if l.startswith(b"content-length:")), 0)
        while len(body) < size:
            body += s.recv(65536)
        path = head.split()[1].decode()
        if path == "/slow":
            time.sleep(5)
        if path == "/sum":
            body = b"%s %d %s" % (head.split()[0], size, hashlib.sha256(body).hexdigest()[:16].encode())
            head = b"sum"
        s.sendall(ANSWERS.get(path) or b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % (len(head) + 1 + len(body)) + head + b"\n" + body)
        if context:
            s.unwrap()
    except OSError:
        pass
    finally:
        s.close()
def serve(context=None):
    listener = socket.create_server(("127.0.0.1", 0), backlog=64)
    def loop():
        while True:
            threading.Thread(target=answer, args=(listener.accept()[0], context), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return listener.getsockname()[1]
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain("leaf.pem", "leaf.key")
with open("sent.bin", "wb") as f:
    f.write(PHOTO)
open("empty.bin", "w").close()
plain, secure = serve(), serve(context)
with open("client.lume", "w") as f:
    f.write('''import http
plain = "http://127.0.0.1:#{arguments[0]}"
secure = "https://localhost:#{arguments[1]}"
def try(what: String, &block: -> http.Response)
  begin
    r = yield
    puts "#{what}: #{r.status} #{r.body}"
  rescue => e
    puts "#{what}: error #{e}"
  end
end
puts http.get("#{plain}/a b".replace(" ", "%20") + "?q=ñ#here").body.replace(arguments[0], "PORT")
puts http.post(secure + "/form", "a=ñ", {"Content-Type" => "x/y", "User-Agent" => "me", "Content-Length" => "9"}).body.replace(arguments[1], "PORT")
puts [http.put(plain, ""), http.patch(plain, ""), http.delete(plain)].map { |r| r.body.lines[0] }
r = http.get(plain + "/headers")
puts "#{r.status} #{r.ok?} #{r.headers} #{r.cookies}"
puts http.get(plain + "/moved").headers["location"] || "?"
try("chunked") { http.get(secure + "/chunked") }
try("until close") { http.get(plain + "/until-close") }
try("until close with TLS") { http.get(secure + "/until-close") }
try("HEAD") { http.request("HEAD", plain + "/head") }
try("cut") { http.get(plain + "/cut") }
try("cut chunk") { http.get(secure + "/cut-chunk") }
try("nonsense") { http.get(plain + "/nonsense") }
try("endless head") { http.get(plain + "/endless-head") }
try("slow") { http.get(secure + "/slow", timeout: 0.5) }
try("another name") { http.get(secure.replace("localhost", "127.0.0.1")) }
try("header") { http.get(plain, {"a" => "b\\r\\nc: d"}) }
try("verb") { http.request("GET /x", plain) }
try("address") { http.get("example.com") }
try("timeout") { http.get(plain, timeout: -1.0) }
r = http.download(secure + "/photo", "photo.bin")
puts "#{r.ok?} #{r.body.size} #{r.file || "?"}"
r = http.download(plain + "/missing-photo", "missing.bin")
puts "#{r.ok?} #{r.body} #{r.file || "?"} #{File.exists?("missing.bin")}"
try("cut download") { http.download(plain + "/cut", "cut.bin") }
puts File.exists?("cut.bin") || File.exists?("cut.bin.part")
try("upload") { http.upload(secure + "/sum", "sent.bin", {"content-type" => "image/png"}) }
try("upload with another verb") { http.upload(plain + "/sum", "sent.bin", verb: "POST") }
try("upload nothing") { http.upload(plain + "/sum", "empty.bin") }
try("upload what is not there") { http.upload(plain + "/sum", "none.bin") }
try("large") { http.get(plain + "/chunked", max: 7) }
try("just enough") { http.get(plain + "/chunked", max: 8) }
try("large download") { http.download(secure + "/photo", "large.bin", max: 1_023_999) }
puts File.exists?("large.bin") || File.exists?("large.bin.part")
puts http.download(plain + "/photo", "photo.bin", max: 1_024_000).ok?
r = http.get(secure + "/gzip")
puts "#{r.body.size} #{r.headers} #{r.content.size} #{r.bytes.size}"
r = http.get(plain + "/gzip", {"accept-encoding" => "gzip"})
puts "#{r.bytes.size} #{r.headers}"
puts http.get(plain + "/gzip-photo").content == File.read_bytes("sent.bin")
puts http.get(plain + "/photo").bytes == File.read_bytes("sent.bin")
try("bad gzip") { http.get(plain + "/bad-gzip") }
try("large gzip") { http.get(plain + "/gzip", max: 7999) }
puts http.request("POST", plain + "/sum", content: File.read_bytes("sent.bin")).body
puts (1..200).par_map { |i| http.get("#{if i % 2 == 0 then plain else secure end}/n", {"x-n" => i.to_s}).body.include?("x-n: #{i}\\r\\n") }.select { |ok| ok }.size
''')
WANT = '''GET /a%20b?q=%C3%B1 HTTP/1.1
host: 127.0.0.1:PORT
accept: */*
user-agent: lume
accept-encoding: gzip
POST /form HTTP/1.1
content-type: x/y
user-agent: me
host: localhost:PORT
accept: */*
accept-encoding: gzip
content-length: 4
a=ñ
["PUT / HTTP/1.1", "PATCH / HTTP/1.1", "DELETE / HTTP/1.1"]
404 false {"x-a" => "1, 2", "content-length" => "0"} ["a=1", "b=2"]
/echo
chunked: 200 abcñdef
until close: 200 all of it
until close with TLS: 200 all of it
HEAD: 200 
cut: error PLAIN: the connection closed before the end
cut chunk: error SECURE: the connection closed before the end
nonsense: error PLAIN: the response has a first line that is not valid
endless head: error PLAIN: the response has a head that is not valid
slow: error SECURE: it took too long
another name: error 127.0.0.1:PORT: invalid peer certificate: certificate not valid for name "127.0.0.1"; certificate is only valid for DnsName("localhost")
header: error the header "a" has characters that are not allowed
verb: error "GET /x" is not a verb of HTTP
address: error this URL does not start with http:// or https://
timeout: error this timeout is not valid
true 0 photo.bin
false nope ? false
cut download: error PLAIN: the connection closed before the end
false
upload: 200 sum
PUT 1024000 SUM
upload with another verb: 200 sum
POST 1024000 SUM
upload nothing: 200 sum
PUT 0 e3b0c44298fc1c14
upload what is not there: error none.bin: not found
large: error PLAIN: the response is larger than 7 bytes
just enough: 200 abcñdef
large download: error SECURE: the response is larger than 1023999 bytes
false
true
6000 {} 0 8000
%d {"content-encoding" => "gzip", "content-length" => "%d"}
true
true
bad gzip: error PLAIN: this data is broken or not compressed
large gzip: error PLAIN: it is larger than the maximum
sum
POST 1024000 SUM
200
'''.replace("%d", str(len(ZIPPED))).replace("SUM", hashlib.sha256(PHOTO).hexdigest()[:16]).replace("PLAIN", "127.0.0.1:PORT").replace("SECURE", "localhost:PORT")
def expect(what, got, want):
    if got != want:
        sys.exit(f"{what}: expected\n{want}\nfound\n{got}")
def run(command, authority):
    r = subprocess.run([*command, str(plain), str(secure)], env={**os.environ, "SSL_CERT_FILE": authority}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60)
    return r.stdout.replace("\n\n", "\n").replace(str(plain), "PORT").replace(str(secure), "PORT")
subprocess.run([lume, "build", "client.lume", "-o", "client"], check=True)
for command in [[lume, "run", "client.lume"], ["./client"]]:
    expect("requests", run(command, "ca.pem"), WANT)
    with open("photo.bin", "rb") as f:
        expect("photo", f.read() == PHOTO, True)
    os.remove("photo.bin")
with open("one.lume", "w") as f:
    f.write('import http\nputs http.get("https://localhost:#{arguments[1]}").status\n')
expect("unknown authority", run([lume, "run", "one.lume"], "leaf.key"), "error: line 2: localhost:PORT: leaf.key has no certificates\n")
openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "other.key", "-out", "other.pem", "-days", "2", "-config", "ca.cnf")
expect("another authority", "invalid peer certificate" in run([lume, "run", "one.lume"], "other.pem"), True)
# A server that keeps its connections. `/drop` closes one that already had a request, without an
# answer, as when both sides decide at the same time. `/quiet-close` closes after the answer.
opened, seen = [], []
def closed(s):
    """Waits until the other side knows it, which in Linux can be after `close`."""
    s.shutdown(socket.SHUT_WR)
    fin_wait2 = 5
    while sys.platform == "linux" and s.getsockopt(socket.IPPROTO_TCP, socket.TCP_INFO, 1)[0] < fin_wait2:
        time.sleep(0.001)
def keep(s, context):
    path = ""
    if context:
        s = context.wrap_socket(s, server_side=True)
    f, n = s.makefile("rb"), 0
    opened.append(1)
    while line := f.readline():
        size = 0
        while (header := f.readline()) != b"\r\n":
            if header.startswith(b"content-length:"):
                size = int(header.split(b":")[1])
        body, n = f.read(size), n + 1
        verb, path = line.decode().split()[:2]
        seen.append(verb + path)
        if path == "/drop" and n > 1:
            break
        extra = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nevil" if path == "/extra" else b""
        close = b"Connection: close\r\n" if path == "/close" else b""
        s.sendall(b"HTTP/1.1 200 OK\r\n%sContent-Length: %d\r\n\r\n%d %s" % (close, len(str(n)) + 1 + len(body), n, body) + extra)
        if path == "/quiet-close":
            closed(s)
            break
    f.close()
    s.close()
    if path == "/quiet-close":
        open("closed", "w").close()
def serve_keeping(context=None):
    listener = socket.create_server(("127.0.0.1", 0), backlog=64)
    def loop():
        while True:
            threading.Thread(target=keep, args=(listener.accept()[0], context), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return listener.getsockname()[1]
with open("keep.lume", "w") as f:
    f.write('''import http
url = arguments[0]
def show(url: String, path: String) -> String
  http.get(url + path).body.strip
end
puts (1..3).map { |i| show(url, "/a") }.join(",")
puts http.put(url, "x").body
puts http.post(url, "y").body
puts show(url, "/quiet-close").size
while !File.exists?("closed")
  sleep(0.01)
end
File.delete("closed")
puts show(url, "/a")
puts show(url, "/drop")
puts show(url, "/close")
puts show(url, "/a")
puts show(url, "/extra")
puts show(url, "/a")
sizes = (1..200).par_map { |i| if http.put(url, "body #{i}").body.ends_with?(" body #{i}") then 1 else 0 end }
puts sizes.sum
''')
KEPT = "1,2,3\n4 x\n1 y\n1\n5\n1\n2\n1\n2\n1\n200\n"
subprocess.run([lume, "build", "keep.lume", "-o", "keep"], check=True)
for url in [f"http://127.0.0.1:{serve_keeping()}", f"https://localhost:{serve_keeping(context)}"]:
    for command in [[lume, "run", "keep.lume"], ["./keep"]]:
        opened.clear(), seen.clear()
        r = subprocess.run([*command, url], env={**os.environ, "SSL_CERT_FILE": "ca.pem", "LUME_THREADS": "8"}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60)
        expect("kept connections", r.stdout, KEPT)
        expect("sent again", (seen.count("GET/drop"), seen.count("POST/")), (2, 1))
        # As many as tasks at the same time, 8 for each core, and those of before.
        expect("few connections", len(opened) < 90, True)
# TLS must only make larger the programs that use it.
for source, uses in {"puts 1": False, "import http\nhttp.serve(0) { |r| http.text(r.path) }": False, 'import http\nputs http.get("x").body': True}.items():
    with open("one.lume", "w") as f:
        f.write(source + "\n")
    subprocess.run([lume, "build", "one.lume", "-o", "one"], check=True)
    with open("one", "rb") as f:
        expect("TLS in " + source, b"certificate" in f.read(), uses)
shutil.rmtree(tmp)
