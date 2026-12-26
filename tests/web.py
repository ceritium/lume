"""Talks to an HTTP server, in memory and as a binary, also with requests that
are wrong or cut short."""
import gzip, hashlib, os, re, shutil, signal, socket, subprocess, sys, tempfile, threading, time
LUME = "../target/release/lume"
tmp = tempfile.mkdtemp(prefix="lume-http-")
SOURCE = os.path.join(tmp, "server.lume")
os.mkdir(os.path.join(tmp, "public"))
for name, data in {"public/big.bin": bytes(range(256)) * 4096, "public/.hidden": b"x", "public/index.html": b"<p>home", "secret.txt": b"x"}.items():
    with open(os.path.join(tmp, name), "wb") as f:
        f.write(data)
os.symlink("../secret.txt", os.path.join(tmp, "public/link.txt"))
with open(SOURCE, "w") as f:
    f.write('''
import http
def handle(req: http.Request, greeting: String) -> http.Response
  case req.path
  when "/hello" then http.html("#{greeting} #{req.query["name"] || "you"}")
  when "/echo" then http.text("#{req.verb} #{req.form} #{req.body.size} #{req.headers["x-test"]}")
  when "/files" then http.text("#{req.form} #{req.body.size} #{req.files.map { |f| {f.field, f.name, f.type, f.size} }}")
  when "/save"
    file = req.file("f")
    if file
      file.save("public/saved.bin")
      return http.text(file.path)
    end
    http.not_found
  when "/long" then http.compressed(req) { http.text("ñandú " * 1000) }
  when "/bytes" then http.bytes("image/png", req.bytes)
  when "/fail" then http.text("#{[1][req.query.size + 5]}")
  when "/split" then http.redirect("/a\\r\\nset-cookie: stolen=1")
  when "/status" then http.respond(1, "text/plain", "")
  when "/work" then http.text("#{(1..20_000).map { |i| "n#{i}" }.par_map(&.size).sum}")
  when "/deep" then http.text(deep(1).to_s)
  when "/ip" then http.text(req.remote_ip)
  when "/cookie"
    r = http.text("ok")
    r.set_cookie!("name", "a b;c")
    r.delete_cookie!("old")
    r
  else http.static("public", req.path) || http.not_found
  end
end
def deep(n: Int) -> Int
  deep(n + 1) + 1
end
greeting = ["Hola", "x"][0]
def only_with_name(req: http.Request, &block: String -> http.Response) -> http.Response
  return http.text("who?") if req.path == "/private" && !req.query.key?("name")
  yield req.query["name"] || "nobody"
end
http.serve(0) { |req|
  only_with_name(req) { |name|
    case req.path
    when "/private" then http.logged(req) { http.text(greeting + name) }
    when "/broken" then http.logged(req) { http.text([name][3]) }
    else
      if req.path.starts_with?("/logged")
        http.logged(req) { http.Response.new(200, {"X-Content-Type-Options" => "nosniff"}, "odd", nil, []) }
      else
        handle(req, greeting)
      end
    end
  }
}
''')
def talk(port, data, close=False):
    with socket.create_connection(("127.0.0.1", port), 20) as s:
        s.sendall(data)
        if close:
            s.shutdown(socket.SHUT_WR)
        out = b""
        while part := s.recv(65536):
            out += part
        return out
def ranges(port, name):
    """The parts of a file of 1 MB, which players and downloads ask for."""
    data, size = bytes(range(256)) * 4096, 1048576
    for value, want in {
        "bytes=0-1": (0, 2), "bytes=1048570-": (1048570, size), "bytes=-5": (size - 5, size), "bytes=300000-9999999": (300000, size),
        "bytes=0-99999999999999999999999": (0, size), "bytes=-9999999": (0, size),
    }.items():
        status, head, body = get(port, "/big.bin", f"Range: {value}\r\n")
        expect(f"{name} {value}", (status, f"content-range: bytes {want[0]}-{want[1] - 1}/{size}\r\n" in head, body == data[want[0]:want[1]]), (206, True, True))
    for value in ["bytes=1048576-", "bytes=-0", "bytes=99999999999999999999999-"]:
        status, head, body = get(port, "/big.bin", f"Range: {value}\r\n")
        expect(f"{name} {value}", (status, f"content-range: bytes */{size}\r\n" in head, body), (416, True, b""))
    for extra in ["Range: bytes=0-1,5-6", "Range: bytes=5-1", "Range: bytes=x-", "Range: bytes=-", "Range: lines=0-1", 'Range: bytes=0-1\r\nIf-Range: "x"', ""]:
        status, head, body = get(port, "/big.bin", extra and extra + "\r\n")
        expect(f"{name} {extra}", (status, "accept-ranges: bytes\r\n" in head, body == data), (200, True, True))
    expect(f"{name} HEAD with a range", get(port, "/big.bin", "Range: bytes=0-1\r\n", verb="HEAD")[::2], (200, b""))
def get(port, target, extra="", verb="GET", body=b""):
    head = f"{verb} {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{extra}"
    if body:
        head += f"Content-Length: {len(body)}\r\n"
    answer = talk(port, head.encode() + b"\r\n" + body)
    head, _, body = answer.partition(b"\r\n\r\n")
    return int(head.split()[1]), head.decode().lower(), body
def multipart(*parts):
    body = b"".join(b"--b0\r\nContent-Disposition: form-data; " + about + b"\r\n\r\n" + data + b"\r\n" for about, data in parts)
    return ["Content-Type: multipart/form-data; boundary=\"b0\"\r\n", "POST", body + b"--b0--\r\n"]
def expect(what, got, want):
    if got != want:
        sys.exit(f"{what}: expected {want!r}, found {got!r}")
def check(port):
    expect("query", get(port, "/hello?name=Ana%20B+c&x")[2], b"Hola Ana B c")
    expect("middleware", get(port, "/private?name=x")[2] + get(port, "/private")[2], b"Holaxwho?")
    expect("error in a middleware", get(port, "/broken")[0], 500)
    expect("default", get(port, "/hello")[2], b"Hola you")
    expect("form", get(port, "/echo", "X-Test: t\r\nContent-Type: application/x-www-form-urlencoded\r\n", "POST", b"a=1&b=%C3%B1&a=2")[2],
           'POST {"a" => "2", "b" => "ñ"} 16 t'.encode())
    long = "ñandú ".encode() * 1000
    for accepts, packed in [("deflate, GZIP;q=0.5, br", True), ("br", False), ("br,", False), ("gzip;q=0", False)]:
        _, head, body = get(port, "/long", f"Accept-Encoding: {accepts}\r\n")
        expect("gzip " + accepts, ("content-encoding: gzip" in head, "vary: accept-encoding" in head), (packed, True))
        expect("text with " + accepts, gzip.decompress(body) if packed else body, long)
    expect("bytes", get(port, "/bytes", "", "POST", bytes(range(256)))[2], bytes(range(256)))
    expect("text as bytes", get(port, "/bytes", "", "POST", b"abc")[2], b"abc")
    photo = bytes(range(256)) * 2000 + b"\r\n--b\r\n"
    sent = multipart((b'name="a"', "ñ\r\n".encode()), (b'name="f"; filename="../x.png"\r\nContent-Type: image/png', photo),
                     (b'name="f"; filename="empty"', b""), (b'name="none"; filename=""', b""))
    expect("files", get(port, "/files", *sent)[2], '{"a" => "ñ\\r\\n"} 0 [{"f", "x.png", "image/png", 512007}, {"f", "empty", "application/octet-stream", 0}]'.encode())
    path = get(port, "/save", *sent)[2].decode()
    expect("saved file", get(port, "/saved.bin")[2], photo)
    expect("temporary file", (os.path.basename(path)[:5], os.path.exists(path)), ("lume-", False))
    expect("no file", get(port, "/save", *multipart((b'name="f"', b"x")))[0], 404)
    expect("cut form", get(port, "/files", *sent[:2], sent[2][:-6])[0], 400)
    expect("no boundary", get(port, "/files", "Content-Type: multipart/form-data\r\n", "POST", b"x")[0], 400)
    expect("files and an error", get(port, "/fail", *sent)[0], 500)
    expect("too many files", get(port, "/files", *multipart(*[(b'name="f"; filename="x"', b"1")] * 101))[0], 400)
    expect("error", get(port, "/fail")[0], 500)
    expect("header injection", get(port, "/split")[0], 500)
    expect("bad status", get(port, "/status")[0], 500)
    expect("parallel work", get(port, "/work")[2], b"108894")
    expect("stack overflow", get(port, "/deep")[0], 500)
    expect("cookie", "set-cookie: name=a%20b%3bc; path=/; httponly; samesite=lax\r\nset-cookie: old=;" in get(port, "/cookie")[1], True)
    expect("address", (get(port, "/ip")[2], get(port, "/ip", "X-Forwarded-For: 6.6.6.6, 1.2.3.4\r\n")[2]), (b"127.0.0.1", b"1.2.3.4"))
    expect("static file", get(port, "/big.bin")[2], bytes(range(256)) * 4096)
    expect("folder", get(port, "/")[2], b"<p>home")
    for path in ["/../secret.txt", "/%2e%2e/secret.txt", "/.hidden", "/link.txt", "/nope", "/%00", "/..%2fsecret.txt", "//etc/passwd"]:
        expect(path, get(port, path)[0], 404)
    status, head, body = get(port, "/big.bin", verb="HEAD")
    expect("HEAD", (status, "content-length: 1048576" in head, body), (200, True, b""))
    ranges(port, "file")
    two = b"GET /hello HTTP/1.1\r\nHost: x\r\n\r\n" + b"GET /nope HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    expect("two requests at once", re.findall(rb"HTTP/1.1 (\d+)", talk(port, two)), [b"200", b"404"])
    for data, status in {
        b"nonsense\r\n\r\n": 400,
        b"GET / HTTP/1.1\r\n\r\n": 400,
        b"POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n": 501,
        b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 99999999999999999999\r\n\r\n": 413,
        b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: +5\r\n\r\nhello": 400,
        b"GET / HTTP/1.1\r\nHost: x\r\nA: " + b"a" * 70000 + b"\r\n\r\n": 431,
    }.items():
        expect(data[:50], int(talk(port, data).split()[1]), status)
    expect("cut short", talk(port, b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 9\r\n\r\nabc", close=True), b"")
    # A path cannot write lines of its own in the log.
    expect("its own nosniff", get(port, "/logged%0AGET%20/x%1B%5B2J")[1].count("x-content-type-options: nosniff"), 1)
    expect("nosniff", get(port, "/hello")[1].count("x-content-type-options: nosniff"), 1)
    # Clients that leave without reading must not end the server.
    for _ in range(20):
        s = socket.create_connection(("127.0.0.1", port), 20)
        s.sendall(b"GET /big.bin HTTP/1.1\r\nHost: x\r\n\r\n")
        s.close()
    bad = []
    def many():
        for i in range(25):
            if get(port, f"/hello?name={i}")[2] != b"Hola %d" % i:
                bad.append(i)
    threads = [threading.Thread(target=many) for _ in range(8)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    expect("many at once", bad, [])
binary = os.path.join(tmp, "server")
subprocess.run([LUME, "build", SOURCE, "-o", binary], check=True)
lume = os.path.abspath(LUME)
uploads = os.path.join(tmp, "uploads")
os.mkdir(uploads)
for command in [[lume, "run", SOURCE], [binary]]:
    server = subprocess.Popen(command, cwd=tmp, env={**os.environ, "TMPDIR": uploads}, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        line = server.stdout.readline()
        check(int(re.fullmatch(r"Listening on http://127\.0\.0\.1:(\d+)\n", line)[1]))
        expect("still running", server.poll(), None)
        expect("temporary files", os.listdir(uploads), [])
    finally:
        server.kill()
    log = server.stderr.read()
    expect("errors in the log", len(re.findall(r"^error: GET .*$", log, re.M)), 5)
    expect("log", re.sub(r"\d+ ms", "", server.stdout.read()), "GET /private 200 \nGET /broken 500 \nGET /logged\\nGET /x\\u{1b}[2J 200 \n")
    expect("line inside of a middleware", 'error: GET "/broken": line 43: index 3' in log, True)
    expect("line of the error", 'error: GET "/fail": line 17: index 5 out of bounds for array of size 1' in log, True)
# The limits of each program: what is in memory and what goes to files.
with open(SOURCE, "w") as f:
    f.write("""import http
http.serve(0, max_body: 200, max_upload: 100_000) { |req|
  next http.text("#{req.files.map(&.size)}") if req.files.size > 0
  http.text("#{req.body.size}")
}
""")
server = subprocess.Popen([lume, "run", SOURCE], env={**os.environ, "TMPDIR": uploads}, stdout=subprocess.PIPE, text=True)
try:
    port = int(server.stdout.readline().rsplit(":", 1)[1])
    half = (b'name="f"; filename="x"', b"x" * 50_000)
    text = (b'name="a"', b"x" * 201)
    expect("largest body", get(port, "/", verb="POST", body=b"x" * 200)[2], b"200")
    expect("large body", get(port, "/", verb="POST", body=b"x" * 201)[0], 413)
    expect("largest files", get(port, "/", *multipart(half, half))[2], b"[50000, 50000]")
    expect("large files", get(port, "/", *multipart(half, half, (half[0], b"x")))[0], 413)
    expect("large field", get(port, "/", *multipart(half, text))[0], 413)
    expect("temporary files after a refusal", os.listdir(uploads), [])
finally:
    server.kill()
# A folder inside of a binary, which works without it.
os.makedirs(os.path.join(tmp, "app/src"))
os.makedirs(os.path.join(tmp, "app/other/css"))
os.rename(os.path.join(tmp, "public"), os.path.join(tmp, "app/public"))
os.symlink("..", os.path.join(tmp, "app/other/css/back"))
for name, data in {"public/a ñ.css": b"", "public/docs/index.html": b"<p>docs", "other/css/x.css": b"other", "secret.txt": b"x"}.items():
    path = os.path.join(tmp, "app", name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
SOURCE = os.path.join(tmp, "app/src/main.lume")
with open(SOURCE, "w") as f:
    f.write("""import http as web
site = web.embed("../public")
other = web.embed("../other")
web.serve(0) { |req|
  next web.text(site.digest(req.query["of"] || "") || "none") if req.path == "/digest"
  next web.text(site.read(req.query["of"] || "") || "none") if req.path == "/read"
  site.file(req.path) || other.file(req.path) || web.not_found
}
""")
subprocess.run([lume, "build", SOURCE, "-o", binary], check=True)
with open(binary, "rb") as f:
    expect("folders of this machine in the binary", os.path.join(tmp, "app").encode() in f.read(), False)
for command in [[lume, "run", SOURCE], [binary]]:
    if command == [binary]:
        shutil.rmtree(os.path.join(tmp, "app"))
    server = subprocess.Popen(command, cwd="/", stdout=subprocess.PIPE, text=True)
    try:
        port = int(server.stdout.readline().rsplit(":", 1)[1])
        photo = bytes(range(256)) * 4096
        expect("embedded", get(port, "/big.bin")[2], photo)
        expect("type", "content-type: text/css; charset=utf-8" in get(port, "/css/x.css")[1], True)
        expect("empty file", get(port, "/a%20%C3%B1.css")[::2], (200, b""))
        expect("embedded folders", [get(port, p)[2] for p in ("/", "/docs", "/docs/")], [b"<p>home", b"<p>docs", b"<p>docs"])
        for path in ["/../secret.txt", "/%2e%2e/secret.txt", "/.hidden", "/link.txt", "/nope", "/css", "/embedded%200/big.bin"]:
            expect(path, get(port, path)[0], 404)
        status, head, body = get(port, "/big.bin", verb="HEAD")
        expect("embedded HEAD", (status, "content-length: 1048576" in head, body), (200, True, b""))
        ranges(port, "embedded")
        expect("digest", get(port, "/digest?of=big.bin")[2].decode(), hashlib.sha256(photo).hexdigest())
        expect("read", get(port, "/read?of=index.html")[2], b"<p>home")
        expect("read nothing", get(port, "/read?of=nope")[2], b"none")
        expect("read what is not text", get(port, "/read?of=big.bin")[0], 500)
        expect("no digest", get(port, "/digest?of=nope")[2], b"none")
        if command != [binary]:
            with open(os.path.join(tmp, "app/other/css/x.css"), "w") as f:
                f.write("changed")
            expect("a change without starting again", get(port, "/css/x.css")[2], b"changed")
    finally:
        server.kill()
# The examples still work.
form = "Content-Type: application/x-www-form-urlencoded\r\n"
for name in "web", "notes":
    source = "main.lume" if name == "web" else "src/main.lume"
    subprocess.run([LUME, "build", f"../examples/{name}/{source}", "-o", binary], check=True)
    server = subprocess.Popen([binary], cwd=f"../examples/{name}", env={"PORT": "0", "DATABASE_URL": "sqlite::memory:"}, stdout=subprocess.PIPE, text=True)
    try:
        port = int(server.stdout.readline().rsplit(":", 1)[1])
        if name == "web":
            expect("sign", get(port, "/sign", form, "POST", b"name=Ana&text=%3Cb%3E")[0], 303)
            expect("signed", b">&lt;b&gt;</p>" in get(port, "/")[2], True)
            expect("style", get(port, "/style.css")[0], 200)
        else:
            expect("no session", get(port, "/api/notes")[0], 303)
            head = get(port, "/signup", form, "POST", b"name=Ana&password=12345678")[1]
            cookie = "Cookie: " + re.search("set-cookie: (session=[^;]+);", head)[1] + "\r\n"
            expect("note", get(port, "/notes", form + cookie, "POST", b"text=milk")[0], 303)
            expect("notes", get(port, "/api/notes", cookie)[2], b'[{"id":1,"text":"milk","user_id":1}]')
            expect("another session", get(port, "/api/notes", "Cookie: session=x\r\n")[0], 303)
            expect("another site", get(port, "/notes", form + cookie + "Origin: http://other\r\n", "POST", b"text=x")[0], 403)
    finally:
        server.kill()
subprocess.run(["rm", "-r", tmp])
