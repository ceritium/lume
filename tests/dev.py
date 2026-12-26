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
def free():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]
port = free()
def get(path="/", cookie="", host="127.0.0.1", timeout=10):
    c = http.client.HTTPConnection(host, port, timeout=timeout)
    c.request("GET", path, headers={"cookie": cookie})
    r = c.getresponse()
    return r.status, r.read().decode(), r.getheader("set-cookie") or ""
def expect(what, fine, got=""):
    if not fine:
        sys.exit(f"{what}: {got!r}\n{''.join(output)}")
def until(what, check, host="127.0.0.1"):
    end = time.time() + 10
    while time.time() < end:
        try:
            got = get(host=host)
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
    # What was missing can be a folder too.
    write("src/main.lume", main("fifth").replace("../public", "../files"))
    until("a folder that is missing", lambda g: "there is no folder" in g[1])
    write("files/style.css", "a")
    until("now it is there", lambda g: "fifth" in g[1])
    # Another host of the same port, and then another port, which closes the first one.
    write("src/main.lume", main("sixth").replace(f"({port})", f'({port}, host: "localhost")'))
    until("another host", lambda g: "sixth" in g[1], host="localhost")
    before, port = port, free()
    write("src/main.lume", main("seventh"))
    until("another port", lambda g: "seventh" in g[1])
    now, port = port, before
    end = time.time() + 10
    while True:
        try:
            get(host="localhost", timeout=0.2)
        except ConnectionRefusedError:
            break
        except OSError:
            pass
        expect("the port of before closes", time.time() < end)
        time.sleep(0.05)
    port = now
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
    dev.wait()
# Without a project, a file that is missing is only known by what asks for it.
alone = os.path.join(tmp.name, "alone")
port = free()
os.remove(os.path.join(tmp.name, "lume.toml"))
write("alone/main.lume", f'require "./orders"\nimport http\nhttp.serve({port}) {{ |r| http.text(hello) }}\n')
output = []
dev = subprocess.Popen([LUME, "dev", "main.lume"], cwd=alone, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
threading.Thread(target=lambda: output.extend(dev.stdout), daemon=True).start()
try:
    end = time.time() + 10
    while not any("waiting" in line for line in output):
        expect("a file that is missing", time.time() < end)
        time.sleep(0.02)
    write("alone/orders.lume", 'def hello -> String\n  "hi"\nend\n')
    until("the file is there", lambda g: g[1] == "hi")
finally:
    dev.kill()
print("lume dev ok")
