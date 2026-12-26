"""lume dev: the port stays open from one version to the next, an error is a page, and the
browser can see that there is something new."""
import http.client, os, re, signal, subprocess, sys, tempfile, threading, time
LUME = os.path.abspath("../target/release/lume")
tmp = tempfile.TemporaryDirectory(prefix="lume-dev-")
def write(name, text):
    os.makedirs(os.path.dirname(os.path.join(tmp.name, name)), exist_ok=True)
    with open(os.path.join(tmp.name, name), "w") as f:
        f.write(text)
def main(text):
    return f'''require "./page"
import http
import web
app = web.app(assets: http.embed("../public"))
http.serve({port}) do |req|
  app.handle(req) {{ |c| if req.path == "/in" then c.redirect("/", session: {{"user" => "ana"}}) else c.html("{text} #{{render("page")}} #{{c.session["user"] || "nobody"}}") end }}
end
'''
import socket
with socket.socket() as s:
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
def get(path="/", cookie=""):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.request("GET", path, headers={"cookie": cookie})
    r = c.getresponse()
    return r.status, r.read().decode(), r.getheader("set-cookie") or ""
def expect(what, fine, got=""):
    if not fine:
        sys.exit(f"{what}: {got!r}\n{''.join(output)}")
def until(what, check):
    end = time.time() + 10
    while time.time() < end:
        try:
            got = get()
            if check(got):
                return got
        except OSError as e:
            got = e
        time.sleep(0.02)
    expect(what, False, got)
web = os.path.abspath("../packages/web")
write("lume.toml", f'[package]\nname = "site"\nversion = "0.1.0"\n\n[dependencies]\nweb = {{ path = "{web}" }}\n')
write("public/style.css", "a")
write("src/page.html.elume", "<b>one</b>\n")
write("src/page.lume", "")
write("src/main.lume", main("first"))
output = []
dev = subprocess.Popen([LUME, "dev"], cwd=tmp.name, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
threading.Thread(target=lambda: output.extend(dev.stdout), daemon=True).start()
try:
    status, body, _ = until("the first version", lambda g: "first" in g[1])
    version = re.search(r'/lume-dev\.js\?(\d+)"', body)[1]
    expect("the version", get("/lume-dev")[1] == version, body)
    expect("the script", "location.reload" in get("/lume-dev.js?1")[1])
    expect("a file", get("/style.css")[1] == "a")
    session = get("/in")[2].split(";")[0]
    expect("the session", "ana" in get(cookie=session)[1])
    # Nobody finds the port closed while there are changes.
    refused, going = [], True
    def visit():
        while going:
            try:
                get("/lume-dev")
            except ConnectionRefusedError as e:
                refused.append(e)
            except OSError:
                pass
            time.sleep(0.005)
    visitor = threading.Thread(target=visit)
    visitor.start()
    write("src/main.lume", main("second"))
    until("a change in the code", lambda g: "second" in g[1])
    expect("a new version", get("/lume-dev")[1] != version)
    expect("the session goes on", "ana" in get(cookie=session)[1])
    write("src/page.html.elume", "<b>two</b>\n")
    until("a change in a template", lambda g: "two" in g[1])
    version = get("/lume-dev")[1]
    write("public/style.css", "body {}")
    until("a change in a file", lambda g: get("/lume-dev")[1] != version)
    write("src/main.lume", main("third") + "puts nothing\n")
    status, body, _ = until("an error", lambda g: g[0] == 500)
    expect("its page", "main.lume: line 8" in body and "/lume-dev.js?" in body, body)
    expect("another program", dev.poll() is None)
    expect("asking with an error", get("/lume-dev")[1] in body)
    write("src/main.lume", 'import http\nraise "it <broke>"\n')
    until("an error when it runs", lambda g: "it &lt;broke>" in g[1])
    write("src/main.lume", main("fourth"))
    until("again", lambda g: "fourth" in g[1])
    going = False
    visitor.join()
    expect("a closed port", refused == [], refused)
    # The program does not stay when lume dev ends in a bad way.
    dev.kill()
    dev.wait()
    end = time.time() + 5
    while time.time() < end:
        try:
            get()
            time.sleep(0.05)
        except OSError:
            break
    else:
        expect("the program ends too", False)
finally:
    dev.kill()
print("lume dev ok")
