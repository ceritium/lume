"""Writes the site as files, for a server that cannot run programs, such as GitHub Pages.
It has no playground.  python3 site/pages.py FOLDER [BASE], where BASE is a path as /lume"""
import os, re, shutil, socket, subprocess, sys, time, urllib.error, urllib.request

here = os.path.dirname(os.path.abspath(__file__))
lume = os.path.join(here, "../target/release/lume")
out = os.path.abspath(sys.argv[1])
base = sys.argv[2].rstrip("/") if len(sys.argv) > 2 else ""
with socket.socket() as s:
    s.bind(("127.0.0.1", 0))
    port = str(s.getsockname()[1])


def get(path):
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}") as r:
            return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()


def save(name, text):
    os.makedirs(os.path.dirname(os.path.join(out, name)), exist_ok=True)
    with open(os.path.join(out, name), "w") as f:
        f.write(text)


def moved(html):
    # Only inside of tags: the examples also have links.
    return re.sub(r"<[^<>]*>", lambda tag: re.sub(r'\b(href|src)="/(?!/)', rf'\1="{base}/', tag[0]), html)


env = {k: v for k, v in os.environ.items() if k != "RUNNER"} | {"PORT": port, "HOST": "127.0.0.1"}
subprocess.run([lume, "build"], cwd=here, check=True)
server = subprocess.Popen([os.path.join(here, "build/site")], cwd=here, env=env, stdout=subprocess.DEVNULL)
try:
    for _ in range(50):
        try:
            get("/")
            break
        except urllib.error.URLError:
            time.sleep(0.1)
    if server.poll() is not None:
        sys.exit("the site did not start")
    shutil.copytree(os.path.join(here, "public"), out, dirs_exist_ok=True)
    with open(os.path.join(out, "site.css")) as f:
        save("site.css", f.read().replace("url(/", f"url({base}/"))
    seen, left = set(), ["/"]
    while left:
        path = left.pop()
        if path in seen or os.path.isfile(os.path.join(out, path[1:])):
            continue
        seen.add(path)
        status, html = get(path)
        if status != 200:
            sys.exit(f"{path} answers {status}")
        save("index.html" if path == "/" else f"{path[1:]}.html", moved(html))
        for tag in re.findall(r"<[^<>]*>", html):
            left += re.findall(r'\b(?:href|src)="(/[^"#]*)', tag)
    save("404.html", moved(get("/nothing-here")[1]))
    print(f"{len(seen)} pages in {out}")
finally:
    server.terminate()
    server.wait()
