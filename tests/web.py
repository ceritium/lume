"""Talks to an HTTP server, in memory and as a binary, also with requests that
are wrong or cut short."""
import os, re, signal, socket, subprocess, sys, tempfile, threading, time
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
  when "/fail" then http.text("#{[1][req.query.size + 5]}")
  when "/split" then http.redirect("/a\\r\\nset-cookie: stolen=1")
  when "/status" then http.respond(1, "text/plain", "")
  when "/work" then http.text("#{(1..20_000).map { |i| "n#{i}" }.par_map(&.size).sum}")
  when "/deep" then http.text(deep(1).to_s)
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
    else handle(req, greeting)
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
def get(port, target, extra="", verb="GET", body=b""):
    head = f"{verb} {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{extra}"
    if body:
        head += f"Content-Length: {len(body)}\r\n"
    answer = talk(port, head.encode() + b"\r\n" + body)
    head, _, body = answer.partition(b"\r\n\r\n")
    return int(head.split()[1]), head.decode().lower(), body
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
    expect("error", get(port, "/fail")[0], 500)
    expect("header injection", get(port, "/split")[0], 500)
    expect("bad status", get(port, "/status")[0], 500)
    expect("parallel work", get(port, "/work")[2], b"108894")
    expect("stack overflow", get(port, "/deep")[0], 500)
    expect("cookie", "set-cookie: name=a%20b%3bc; path=/; httponly; samesite=lax\r\nset-cookie: old=;" in get(port, "/cookie")[1], True)
    expect("static file", get(port, "/big.bin")[2], bytes(range(256)) * 4096)
    expect("folder", get(port, "/")[2], b"<p>home")
    for path in ["/../secret.txt", "/%2e%2e/secret.txt", "/.hidden", "/link.txt", "/nope", "/%00", "/..%2fsecret.txt", "//etc/passwd"]:
        expect(path, get(port, path)[0], 404)
    status, head, body = get(port, "/big.bin", verb="HEAD")
    expect("HEAD", (status, "content-length: 1048576" in head, body), (200, True, b""))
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
for command in [[lume, "run", SOURCE], [binary]]:
    server = subprocess.Popen(command, cwd=tmp, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        line = server.stdout.readline()
        check(int(re.fullmatch(r"Listening on http://127\.0\.0\.1:(\d+)\n", line)[1]))
        expect("still running", server.poll(), None)
    finally:
        server.kill()
    log = server.stderr.read()
    expect("errors in the log", len(re.findall(r"^error: GET .*$", log, re.M)), 5)
    expect("log", re.sub(r"\d+ ms", "", server.stdout.read()), "GET /private 200 \nGET /broken 500 \n")
    expect("line inside of a middleware", 'error: GET "/broken": line 32: index 3' in log, True)
    expect("line of the error", 'error: GET "/fail": line 7: index 5 out of bounds for array of size 1' in log, True)
# The examples still work.
form = "Content-Type: application/x-www-form-urlencoded\r\n"
for name in "web", "notes":
    subprocess.run([LUME, "build", f"../examples/{name}/main.lume", "-o", binary], check=True)
    server = subprocess.Popen([binary], cwd=f"../examples/{name}", env={"PORT": "0", "DATABASE_URL": "sqlite::memory:"}, stdout=subprocess.PIPE, text=True)
    try:
        port = int(server.stdout.readline().rsplit(":", 1)[1])
        if name == "web":
            expect("sign", get(port, "/sign", form, "POST", b"name=Ana&text=%3Cb%3E")[0], 303)
            expect("signed", b"<p>&lt;b&gt;</p>" in get(port, "/")[2], True)
            expect("style", get(port, "/style.css")[0], 200)
        else:
            expect("no session", get(port, "/api/notes")[0], 303)
            head = get(port, "/signup", form, "POST", b"name=Ana&password=12345678")[1]
            cookie = "Cookie: " + re.search("set-cookie: (session=[0-9a-f]{64});", head)[1] + "\r\n"
            expect("note", get(port, "/notes", form + cookie, "POST", b"text=milk")[0], 303)
            expect("notes", get(port, "/api/notes", cookie)[2], b'[{"id":1,"text":"milk"}]')
            expect("another session", get(port, "/api/notes", "Cookie: session=x\r\n")[0], 303)
    finally:
        server.kill()
subprocess.run(["rm", "-r", tmp])
