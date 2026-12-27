"""The sql package with files, many threads and a PostgreSQL server of its own."""
import glob, os, re, shutil, subprocess, sys, tempfile, threading, urllib.request
LUME = os.path.abspath("../target/release/lume")
tmp = tempfile.mkdtemp(prefix="lume-db-", dir="/tmp")
SOURCE = f"{tmp}/server.lume"
with open(SOURCE, "w") as f:
    f.write('''
import http
import sql
address = arguments[0]
db = sql.open(address)
begin
  db.migrate(["create table visits (id integer primary key, name text not null, big bigint, ok integer)", "create table broken ("])
rescue => e
  puts "refused"
end
steps = ["create table visits (id integer primary key, name text not null, big bigint, ok integer); create table total (n integer)", "insert into total values (0)"]
db.migrate(steps)
db.migrate(steps)
puts db.exec("insert into visits values ($1, $2, $3, $4)", 0, "ñ'; drop table visits; --", 9_007_199_254_740_993, nil)
puts db.query("select id, name, big, ok, name as again from visits where name = $1", "ñ'; drop table visits; --")
puts db.first("select $2 || $1 as swapped", "a", "b")
begin
  db.exec("insert into visits (id, name) values ($1, $2)", 0, "twice")
rescue => e
  puts e.downcase.include?("unique")
end
# What a transaction leaves open is undone when it is released.
c = db.connection
c.script("begin")
c.exec("delete from visits")
puts c.first("select count(*) as n from visits")
c.release
puts db.first("select count(*) as n from visits")
begin
  db.transaction { |c|
    c.exec("delete from visits")
    raise "changed my mind"
  }
rescue => e
  puts "#{e} #{db.first("select count(*) as n from visits")}"
end
begin
  c.query("select 1")
rescue => e
  puts e
end
# More tasks than connections.
puts (1..40).par_map { |i| (db.first("select $1 as n", i.to_s) || {"n" => "0"})["n"] || "0" }.join(" ")
def visit(db: sql.Db, id: Int) -> http.Response
  db.transaction { |c|
    c.exec("insert into visits (id, name) values ($1, $2)", id, "visitor")
    c.exec("update total set n = n + 1")
    row = c.first("select n from total")
    http.text(if row then row["n"] || "" else "" end)
  }
end
http.serve(0) { |req| visit(db, (req.path[1..-1]).to_i || 0) }
''')
def check(command, address):
    server = subprocess.Popen(command + [address], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    lines = []
    for line in server.stdout:
        if line.startswith("Listening"):
            break
        lines.append(line)
    else:
        sys.exit(f"{command} ended: {''.join(lines)}{server.stderr.read()}")
    row = '''{"id" => "0", "name" => "ñ'; drop table visits; --", "big" => "9007199254740993", "again" => "ñ'; drop table visits; --"}'''
    expected = ["refused", "1", f"[{row}]", '{"swapped" => "ba"}', "true", '{"n" => "0"}', '{"n" => "1"}', 'changed my mind {"n" => "1"}', "sql: the database is closed", " ".join(map(str, range(1, 41)))]
    got = "".join(lines).splitlines()
    if got != expected:
        sys.exit(f"{command} {address}\nexpected {expected}\nfound    {got}")
    url = re.search(r"http://\S+", line)[0]
    seen, bad = [], []
    def visits(start):
        for i in range(25):
            try:
                seen.append(int(urllib.request.urlopen(f"{url}/{start + i}", timeout=20).read()))
            except Exception as e:
                bad.append(e)
    threads = [threading.Thread(target=visits, args=(1 + n * 100,)) for n in range(16)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    server.kill()
    if bad or max(seen) != 400:
        sys.exit(f"{command}: {len(bad)} requests failed, {max(seen, default=0)} of 400 visits. {bad[:1]} {server.stderr.read()[:500]}")

binary = f"{tmp}/server"
subprocess.run([LUME, "build", SOURCE, "-o", binary], check=True)
commands = [[LUME, "run", SOURCE], [binary]]
# Only the programs that use it have SQLite inside.
with open(f"{tmp}/none.lume", "w") as f:
    f.write("puts 1\n")
subprocess.run([LUME, "build", f"{tmp}/none.lume", "-o", f"{tmp}/none"], check=True)
has = [b"SQLite format 3" in open(path, "rb").read() for path in (binary, f"{tmp}/none")]
if has != [True, False]:
    sys.exit(f"SQLite in a program with sql, and in one without it: {has}")
try:
    for i, command in enumerate(commands):
        check(command, f"sqlite:{tmp}/{i}.db")
    places = [os.path.dirname(shutil.which("initdb") or "/x/x")] + sorted(glob.glob("/usr/lib/postgresql/*/bin") + glob.glob("/opt/homebrew/opt/postgresql@*/bin"))
    tools = [p for p in places if os.path.exists(f"{p}/initdb")]
    if not tools:
        print("PostgreSQL is not installed, so it was not tested")
        sys.exit()
    bin = tools[-1]
    data = f"{tmp}/pg"
    env = dict(os.environ, LC_ALL="C")
    subprocess.run([f"{bin}/initdb", "-D", data, "-U", "lume", "-A", "trust", "-E", "UTF8", "--no-sync"], check=True, stdout=subprocess.DEVNULL, env=env)
    pg_ctl = [f"{bin}/pg_ctl", "-D", data, "-w", "-l", f"{tmp}/log"]
    start = pg_ctl + ["-o", f"-c listen_addresses='' -k {tmp} -c fsync=off", "start"]
    subprocess.run(start, check=True, stdout=subprocess.DEVNULL, env=env)
    try:
        for i, command in enumerate(commands):
            subprocess.run([f"{bin}/createdb", "-h", tmp, "-U", "lume", f"test{i}"], check=True)
            check(command, f"postgres://lume@/test{i}?host={tmp}")
        # Several programs that start at the same time with a database that has nothing.
        with open(f"{tmp}/migrate.lume", "w") as f:
            f.write('import sql\nsql.open(arguments[0]).migrate(["create table a (n int)", "create table b (n int)"])\nputs "done"\n')
        subprocess.run([LUME, "build", f"{tmp}/migrate.lume", "-o", f"{tmp}/migrate"], check=True)
        for i in range(5):
            subprocess.run([f"{bin}/createdb", "-h", tmp, "-U", "lume", f"new{i}"], check=True)
            many = [subprocess.Popen([f"{tmp}/migrate", f"postgres://lume@/new{i}?host={tmp}"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) for _ in range(12)]
            said = [p.communicate()[0] for p in many]
            if said != ["done\n"] * 12:
                sys.exit(f"migrations at the same time: {said}")
        # The tables and models of packages/ar and packages/mvc, which their own tests try with SQLite.
        for package, name, passed in (("packages/ar", "table", 5), ("packages/ar", "names", 2), ("packages/ar", "model", 11), ("packages/ar", "query", 12), ("tests/mvc", "model", 19), ("tests/mvc", "form", 8), ("tests/mvc", "routes", 9), ("examples/blog", "blog", 5)):
            db = f"{os.path.basename(package)}_{name}"
            subprocess.run([f"{bin}/createdb", "-h", tmp, "-U", "lume", db], check=True)
            address = f"postgres://lume@/{db}?host={tmp}"
            tests = subprocess.run([LUME, "test", f"tests/{name}.lume"], cwd=f"../{package}", env=dict(os.environ, DATABASE_URL=address, TEST_DATABASE=address), capture_output=True, text=True)
            if tests.returncode or f"{passed} passed" not in tests.stdout:
                sys.exit(f"{package} with PostgreSQL: {tests.stdout}{tests.stderr}")
        # And a site that packages/mvc generates. Its command runs without its packages, which are not needed for that.
        packages = os.path.abspath("../packages")
        shutil.copytree(f"{packages}/mvc", f"{tmp}/mvc")
        with open(f"{tmp}/mvc/lume.toml", "w") as f:
            f.write('[package]\nname = "mvc"\nversion = "0.1.0"\n')
        for args in (["new", "site"], ["generate", "note", "title:String", "text:Text", "order:Int", "price:Float", "done:Bool"], ["generate", "accounts"], ["generate", "task", "name:String", "user:User"], ["generate", "step", "name:String", "done:Bool", "task:Task"]):
            subprocess.run([LUME, "run", f"{tmp}/mvc/src/main.lume", *args], cwd=tmp if args[0] == "new" else f"{tmp}/site", check=True, stdout=subprocess.DEVNULL)
        for name in ("notes", "accounts", "tasks", "steps"):
            subprocess.run([f"{bin}/createdb", "-h", tmp, "-U", "lume", name], check=True)
        paths = "".join(f'{p} = {{ path = "{packages}/{p}" }}\n' for p in ("ar", "mvc", "web"))
        for name, change in (("lume.toml", lambda t: t[:t.index("ar = ")] + paths), *((f"tests/{db}.lume", lambda t, db=db: t.replace("sqlite::memory:", f"postgres://lume@/{db}?host={tmp}")) for db in ("notes", "accounts", "tasks", "steps"))):
            with open(f"{tmp}/site/{name}") as f:
                text = change(f.read())
            with open(f"{tmp}/site/{name}", "w") as f:
                f.write(text)
        site = subprocess.run([LUME, "test"], cwd=f"{tmp}/site", capture_output=True, text=True)
        if site.returncode or "4 passed" not in site.stdout:
            sys.exit(f"a new site with PostgreSQL: {site.stdout}{site.stderr}")
        wrong = subprocess.run([binary, f"postgres://lume@/nope?host={tmp}"], capture_output=True, text=True)
        if 'line 5: sql: ' not in wrong.stderr or 'database "nope" does not exist' not in wrong.stderr:
            sys.exit(f"unexpected: {wrong.stderr}")
        print("tested with", subprocess.check_output([f"{bin}/postgres", "--version"], text=True).strip())
    finally:
        subprocess.run(pg_ctl + ["-m", "immediate", "stop"], check=True, stdout=subprocess.DEVNULL)
finally:
    shutil.rmtree(tmp)
