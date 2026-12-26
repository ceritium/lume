"""Every example of the documentation compiles and gives the output that it shows, and so
does the session of the console."""
import concurrent.futures, glob, os, re, subprocess, sys, tempfile
lume = os.path.abspath("../target/release/lume")
tmp = tempfile.mkdtemp(prefix="lume-site-")


def check(example):
    name, code, want = example
    folder = tempfile.mkdtemp(dir=tmp)
    file = f"{folder}/main.lume"
    with open(file, "w") as f:
        f.write(code)
    command = [lume, "build", file, "-o", f"{folder}/main"] if want is None else [lume, "run", "main.lume"]
    r = subprocess.run(command, cwd=folder, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60)
    if want is None:
        return None if r.returncode == 0 else f"{name}: {code}{r.stdout}"
    style = subprocess.run([lume, "fmt", "-"], input=code, capture_output=True, text=True).stdout
    if style != code:
        return f"{name}: is not in the style of lume fmt, which is:\n{style}"
    return None if r.stdout == want else f"{name}: {code}--- got:\n{r.stdout}--- want:\n{want}"


examples = []
for path in sorted(glob.glob("../site/docs/*.md")):
    with open(path) as f:
        for code, _, want in re.findall(r"```lume[^\n]*\n(.*?)```(\n\n```output\n(.*?)```)?", f.read(), re.S):
            examples.append((os.path.basename(path), code, want if _ else None))
with open("../site/docs/console.md") as f:
    session = re.search(r"```console\n(.*?)```", f.read(), re.S)[1]
typed = "".join(line[2:] for line in session.splitlines(True) if line[:2] in ("> ", ". "))
shown = "".join(line for line in session.splitlines(True) if line[:2] not in ("> ", ". "))
r = subprocess.run([lume, "repl"], input=typed, capture_output=True, text=True, timeout=60)
if r.stdout.split("\n", 1)[1] != shown:
    sys.exit(f"console.md: the console gives:\n{r.stdout}")
for path in glob.glob("../site/samples/*.lume"):
    with open(path) as f:
        examples.append((os.path.basename(path), f.read(), None))
with concurrent.futures.ThreadPoolExecutor(4) as pool:
    bad = [b for b in pool.map(check, examples) if b]
r = subprocess.run([lume, "run", "export", f"{tmp}/pages", "/base"], cwd="../site", capture_output=True, text=True, timeout=120)
if r.returncode:
    bad.append(f"export: {r.stdout}{r.stderr}")
else:
    with open(f"{tmp}/pages/index.html") as f:
        home = f.read()
    if 'href="/base/docs/start"' not in home or 'href="/base/play"' not in home or not os.path.exists(f"{tmp}/pages/docs/design.html"):
        bad.append("export: the files are not right")
    with open(f"{tmp}/pages/llms-full.txt") as f:
        plain = f.read()
    for name in re.findall(r"\]\(https://ceritium.github.io/lume/([^)#]*)", plain):
        if not any(os.path.isfile(f"{tmp}/pages/{name}{end}") for end in ("", ".html", "index.html")):
            bad.append(f"llms-full.txt: there is no {name}")
    if "](/" in plain or plain.count("\n# ") < 13:
        bad.append("llms-full.txt: something is missing")
print("\n".join(bad))
sys.exit(bool(bad) or len(examples) < 20)
