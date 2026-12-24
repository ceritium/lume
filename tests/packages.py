"""Creates packages in local git repositories and uses them from a project."""
import os, shutil, subprocess, sys, tempfile
LUME = os.path.abspath("../target/release/lume")
tmp = os.path.realpath(tempfile.mkdtemp(prefix="lume-packages-"))
env = dict(os.environ, LUME_HOME=f"{tmp}/home", LUME_INDEX=f"file://{tmp}/index", GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1",
           **{f"GIT_{who}_{what}": "test@example.com" for who in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")})

def run(*command, cwd, ok=True):
    r = subprocess.run(command, cwd=f"{tmp}/{cwd}", env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    if (r.returncode == 0) != ok:
        sys.exit(f"{command} in {cwd} ended with {r.returncode}:\n{r.stdout}{r.stderr}")
    return r.stdout + r.stderr
def lume(*args, cwd="app", ok=True):
    return run(LUME, *args, cwd=cwd, ok=ok)
def expect(what, got, want):
    if want not in got:
        sys.exit(f"{what}: expected {want!r} in:\n{got}")
def write(path, text):
    os.makedirs(os.path.dirname(f"{tmp}/{path}"), exist_ok=True)
    with open(f"{tmp}/{path}", "w") as f:
        f.write(text)
def read(path):
    with open(f"{tmp}/{path}") as f:
        return f.read()
def commit(repo):
    if not os.path.exists(f"{tmp}/{repo}/.git"):
        run("git", "init", "-q", cwd=repo)
    run("git", "add", "-A", cwd=repo)
    run("git", "commit", "-q", "--allow-empty", "-m", "x", cwd=repo)
def release(name, version, code, needs=""):
    write(f"{name}/lume.toml", f'[package]\nname = "{name}"\nversion = "{version}"\n[dependencies]\n{needs}')
    write(f"{name}/src/lib.lume", code)
    commit(name)
    run("git", "tag", "-a", f"v{version}", "-m", version, cwd=name)
def url(name):
    return f"file://{tmp}/{name}"

release("words", "1.0.0", 'def shout(s: String) -> String\n  s.upcase\nend\n')
release("words", "1.2.0", 'require "./marks"\ndef shout(s: String) -> String\n  s.upcase + mark\nend\ndef fail(n: Int) -> Int\n  1 / n\nend\n')
# The file that 1.2.0 needs was missing: 1.2.1 has it.
write("words/src/marks.lume", 'struct Mark\n  text: String\nend\ndef mark -> String\n  Mark.new("!").text\nend\n')
release("words", "1.2.1", read("words/src/lib.lume"))
release("words", "2.0.0", 'struct Mark\n  text: String\nend\ndef shout(s: String) -> String\n  "two"\nend\n')
release("greet", "0.1.0", 'import words\ndef hello(name: String) -> String\n  words.shout("hello " + name)\nend\n', 'words = "1.0"\n')
write("index/packages/words.toml", f'git = "{url("words")}"\n')
write("index/packages/greet.toml", f'git = "{url("greet")}"\n')
commit("index")

os.makedirs(f"{tmp}/x")
expect("new", lume("new", "app", cwd="."), "Created app")
expect("run", lume("run"), "Hello\n")
expect("new twice", lume("new", "app", cwd=".", ok=False), "app already exists")
expect("bad name", lume("new", "My-App", cwd=".", ok=False), "is not a name for a package")
expect("standard name", lume("add", "http", ok=False), "comes with Lume")
expect("no project", lume("run", cwd="x", ok=False), "there is no lume.toml here")

expect("add", lume("add", "greet"), "Added greet 0.1.0")
expect("manifest", read("app/lume.toml"), 'greet = "0.1"\n')
expect("lock", read("app/lume.lock"), 'name = "words"\nversion = "1.2.1"')
write("app/src/main.lume", 'import greet\nputs greet.hello("ana")\nputs arguments\n')
expect("use", lume("run", "a", "b"), 'HELLO ANA!\n["a", "b"]\n')
expect("list", lume("packages"), f"words 1.2.1 ({url('words')})")
lume("build")
expect("binary", run(f"{tmp}/app/build/app", cwd="x"), "HELLO ANA!")
write("app/src/main.lume", 'import words\n')
expect("only declared packages", lume("run", ok=False), "unknown package 'words': add it with lume add words")

# A package can bring a command, which runs with the version of the project or with the newest.
shutil.copytree("../packages/web", f"{tmp}/web")
write("index/packages/web.toml", f'git = "{url("web")}"\n')
commit("index")
shutil.copytree("../packages/ar", f"{tmp}/ar")
write("index/packages/ar.toml", f'git = "{url("ar")}"\n')
commit("index")
commit("ar")
run("git", "tag", "v" + read("ar/lume.toml").split('version = "')[1].split('"')[0], cwd="ar")
version = read("web/lume.toml").split('version = "')[1].split('"')[0]
def tag_web(version):
    commit("web")
    run("git", "tag", f"v{version}", cwd="web")
tag_web(version)
expect("no command", lume("exec", "greet", ok=False), "the package greet has no command")
expect("unknown command", lume("exec", "nope", cwd="x", ok=False), "there is no package 'nope' in the index")
expect("new site", lume("exec", "web", "new", "blog", cwd="x"), "Created blog")
if os.path.exists(f"{tmp}/x/lume.lock"):
    sys.exit("lume exec left a lock outside of a project")
expect("version of the site", read("x/blog/lume.toml"), 'web = "0.2"')
expect("resource", lume("exec", "web", "generate", "blog_post", "title:String", "text:Text", "order:Int", "price:Float", "public:Bool", cwd="x/blog"), "http://localhost:3000/blog_posts")
expect("accounts", lume("exec", "web", "generate", "accounts", cwd="x/blog"), "The resources now ask for an account")
lume("exec", "web", "generate", "box", "open:Bool", cwd="x/blog")
expect("owned", lume("exec", "web", "generate", "reply", "text:Text", "blog_post:BlogPost", "user:User", cwd="x/blog"), "Each user only sees their own.")
expect("relations", read("x/blog/src/models/blog_post.lume"), "  has_many replies: Reply\n  #=> def replies -> ar.Many[Reply]\nend")
expect("nested twice", lume("exec", "web", "generate", "vote", "up:Bool", "reply:Reply", cwd="x/blog"), "the page of a reply")
expect("two parents", lume("exec", "web", "generate", "y", "a:Int", "box:Box", "reply:Reply", cwd="x/blog", ok=False), "can belong to one other")
for name in ("edit", "int", "string"):
    expect(f"a resource called {name}", lume("exec", "web", "generate", name, "a:Int", cwd="x/blog", ok=False), f"{name} cannot be the name of a resource")
expect("field of the owner", lume("exec", "web", "generate", "y", "user_id:Int", "user:User", cwd="x/blog", ok=False), "the field user_id is repeated")
# Its table is a word of SQL.
lume("exec", "web", "generate", "value", "a:Int", cwd="x/blog")
lume("exec", "web", "generate", "reference", "a:Int", "value:Value", cwd="x/blog")
expect("accounts twice", lume("exec", "web", "generate", "accounts", cwd="x/blog", ok=False), "this site already has src/models/user.lume")
write("web/src/main.lume", 'puts "newer"\n')
write("web/lume.toml", read("web/lume.toml").replace(version, "0.9.0"))
tag_web("0.9.0")
expect("newest command", lume("exec", "web", cwd="x"), "newer")
before = read("x/blog/src/routes.lume")
expect("command of the lock", lume("exec", "web", "generate", "box", "open:Bool", cwd="x/blog", ok=False), "src/models/box.lume already exists")
if read("x/blog/src/routes.lume") != before:
    sys.exit("a failed generate changed the routes")
expect("style of the site", lume("fmt", "--check", cwd="x/blog") + "ok", "ok")
if (tests := lume("test", cwd="x/blog")).count("1 passed") != 7 or "4 passed" not in tests:
    sys.exit(f"tests of the site:\n{tests}")
expect("console of the site", run("sh", "-c", f"echo 'BlogPost.count' | {LUME} console", cwd="x/blog"), "=> 0\n")
# Through a link, as when it is installed in a folder of the PATH.
os.symlink(LUME, f"{tmp}/x/lume")
expect("build with a link", run(f"{tmp}/x/lume", "build", cwd="x/blog"), "Built build/blog")

# The lock keeps versions until lume update, and works without the network.
release("words", "1.3.0", 'def shout(s: String) -> String\n  "three"\nend\n')
write("app/src/main.lume", 'import greet\nputs greet.hello("ana")\n')
os.rename(f"{tmp}/words", f"{tmp}/away")
expect("offline", lume("run"), "HELLO ANA!")
before = read("app/lume.lock")
lume("update", ok=False)
os.rename(f"{tmp}/away", f"{tmp}/words")
if read("app/lume.lock") != before:
    sys.exit("a failed update changed the lock")
expect("update", lume("update", "words"), "words: 1.2.1 -> 1.3.0")
expect("updated", lume("run"), "three")
expect("update again", lume("update"), "Everything is up to date")

# A single version for those that are compatible.
manifest = read("app/lume.toml")
expect("conflict", lume("add", "words", "--version", "=1.9.0", ok=False), "no version of words fits: app wants =1.9.0. There are: 1.0.0, 1.2.0, 1.2.1, 1.3.0, 2.0.0")
if read("app/lume.toml") != manifest:
    sys.exit("a failed add changed the manifest")
expect("exact", lume("add", "words", "--version", "=1.2.1"), "Added words 1.2.1")
write("app/src/main.lume", 'import words as w\nimport greet\nputs greet.hello(w.shout("x"))\nputs w.fail(0)\n')
expect("error in a package", lume("run", ok=False), "HELLO X!!\nerror: words/src/lib.lume: line 6: division by zero")
# And one for each of those that are not.
release("loud", "0.1.0", 'import words\n', 'words = "1.3"\n')
lume("add", "words", "--version", "=1.2.1")
expect("conflict between two", lume("add", "loud", "--git", url("loud"), ok=False), "no version of words fits: app wants =1.2.1, greet wants 1.0, loud wants 1.3")
expect("two versions", lume("add", "words", "--version", "2"), "Added words 2.0.0")
write("app/src/main.lume", 'import words\nimport greet\nputs greet.hello("x") + words.shout("x")\n')
expect("each with its own", lume("run"), "HELLO X!two")
expect("list both", lume("packages"), f"words 1.2.1 ({url('words')})\nwords 2.0.0 ({url('words')})")
expect("another name", lume("add", "words", "--version", "1.0", "--as", "words_old"), "Added words 1.2.1")
expect("manifest with a name", read("app/lume.toml"), 'words_old = { package = "words", version = "1.0" }')
write("app/src/main.lume", 'import words\nimport words_old as old\nputs old.shout("x") + words.shout("x")\nm: words.Mark = old.Mark.new("x")\n')
expect("types of two versions", lume("run", ok=False), "expected words 2.0.0.Mark, found words 1.2.1.Mark")
write("app/src/main.lume", 'import words\nimport words_old as old\nputs old.Mark.new("x")\nputs old.shout("x") + words.shout("x")\nputs old.fail(0)\n')
expect("line of the right version", lume("run", ok=False), 'Mark(text: "x")\nX!two\nerror: words 1.2.1/src/lib.lume: line 6: division by zero')
lume("build")
expect("binary with two versions", run(f"{tmp}/app/build/app", cwd="app", ok=False), "X!two")
lume("remove", "words_old")
expect("remove", lume("remove", "words"), "Removed words")
expect("remove twice", lume("remove", "words", ok=False), "words is not in the [dependencies]")
expect("unknown", lume("add", "nope", ok=False), "there is no package 'nope' in the index")
shutil.copytree(f"{tmp}/words", f"{tmp}/other")
expect("two places", lume("add", "words", "--git", url("other"), ok=False), "words comes from two places")
expect("no commands in addresses", lume("add", "words", "--git", "ext::sh -c id", ok=False), "is not an https, ssh or file address")

# A tag that moves does not change what the lock says.
lock = read("app/lume.lock")
write("greet/src/lib.lume", 'def hello(name: String) -> String\n  "changed"\nend\n')
commit("greet")
run("git", "tag", "-f", "-a", "v0.1.0", "-m", "x", cwd="greet")
write("app/src/main.lume", 'import greet\nputs greet.hello("ana")\n')
shutil.rmtree(f"{tmp}/home/packages")
expect("moved tag", lume("run"), "HELLO ANA")
shutil.rmtree(f"{tmp}/home")
expect("moved tag in a new machine", lume("run"), "HELLO ANA")
run("git", "checkout", "-q", "--orphan", "rewritten", cwd="greet")
commit("greet")
run("git", "tag", "-f", "-a", "v0.1.0", "-m", "x", cwd="greet")
shutil.rmtree(f"{tmp}/home")
expect("rewritten history", lume("run", ok=False), "no longer has the commit")
if read("app/lume.lock") != lock:
    sys.exit("a moved tag changed the lock")

# Two packages that need each other, by path.
for name, other in (("left", "right"), ("right", "left")):
    write(f"{name}/lume.toml", f'[package]\nname = "{name}"\nversion = "0.1.0"\n[dependencies]\n{other} = {{ path = "../{other}" }}\n')
write("left/src/lib.lume", 'import right\ninterface Sized\n  def larger(than: Sized) -> Bool\nend\nstruct Box\n  n: Int\n  def larger(than: Box) -> Bool\n    n > than.n\n  end\nend\ndef one -> Int\n  1\nend\ndef both -> Int\n  right.two(Box.new(5))\nend\n')
write("right/src/lib.lume", 'import left\ndef two(b: left.Box) -> Int\n  left.one + if largest(b, left.Box.new(4)).larger(b) then 100 else b.n end\nend\ndef largest(a: left.Sized, b: left.Sized) -> left.Sized\n  if a.larger(b) then a else b end\nend\n')
lume("new", "local", cwd=".")
lume("add", "left", "--path", "../left", cwd="local")
write("local/src/main.lume", "import left\nputs left.both\n")
expect("cycle", lume("run", cwd="local"), "6\n")

# Tests of a library, which import it by its name, and of a program.
lume("new", "tested", "--lib", cwd=".")
expect("first test", lume("test", cwd="tested"), "tests/tested.lume\n  1 passed\n")
write("tested/tests/more.lume", """import tested
def same(a: Int, b: Int)
  assert a == b
end
test "in a function" do
  same(1, 2)
end
test "text" do
  assert tested.hello("Eva") == "Hello"
end
test "others" do
  assert [1] == [1]
  assert 1 > 2
end
test "optional" do
  name: String? = tested.hello("x")
  assert name
  assert name.size == 7
  assert name.size == 7 && name == "y"
end
test "error" do
  puts [1][4]
end
""")
write("tested/tests/stops.lume", 'test "fine" do\n  assert true\nend\nputs 1 / (1 - 1)\n')
expect("failed tests", lume("test", cwd="tested", ok=False), """tests/more.lume
  FAIL  in a function
        line 3: expected 2, found 1
  FAIL  text
        line 9: expected "Hello", found "Hello Eva"
  FAIL  others
        line 13: 1 > 2 is false
  FAIL  optional
        line 19: the condition is false
  FAIL  error
        line 22: index 4 out of bounds for array of size 1
  0 passed, 5 failed
tests/stops.lume
tests/tested.lume
  1 passed
error: line 4: division by zero
2 of 3 files failed""")
expect("no tests", lume("test", cwd="app", ok=False), "error: there is no folder tests here")
lume("new", "adder", cwd=".")
write("adder/src/sums.lume", "def add(a: Int, b: Int) -> Int\n  a + b\nend\n")
write("adder/tests/sums.lume", 'require "../src/sums"\ntest "adds" do\n  assert add(1, 2) == 3\nend\n')
expect("tests of a program", lume("test", cwd="adder/src"), "tests/sums.lume\n  1 passed\n")

# Publishing is a tag.
lume("new", "tools", "--lib", cwd=".")
expect("check", lume("run", cwd="tools", ok=False), "this package is a library")
lume("check", cwd="tools")
commit("tools")
os.makedirs(f"{tmp}/remote.git")
run("git", "init", "-q", "--bare", cwd="remote.git")
run("git", "remote", "add", "origin", url("remote.git"), cwd="tools")
write("tools/src/lib.lume", "def broken -> Int\n  nope\nend\n")
expect("publish broken code", lume("publish", cwd="tools", ok=False), "line 2: unknown name 'nope'")
write("tools/src/lib.lume", "def fine -> Int\n  7\nend\n")
expect("publish without a commit", lume("publish", cwd="tools", ok=False), "not in git yet")
commit("tools")
expect("publish", lume("publish", cwd="tools"), "Published tools 0.1.0")
expect("publish again", lume("publish", cwd="tools", ok=False), "v0.1.0 is already published")
lume("add", "tools", "--git", url("remote.git"), cwd="local")
write("local/src/main.lume", "import tools\nputs tools.fine\n")
expect("use what was published", lume("run", cwd="local"), "7\n")

# Several packages can live in folders of the same repository, each with its own tags.
os.makedirs(f"{tmp}/many.git")
run("git", "init", "-q", "--bare", cwd="many.git")
write("many/README.md", "Two packages\n")
write("many/packages/base/lume.toml", '[package]\nname = "base"\nversion = "0.3.0"\n')
write("many/packages/base/src/lib.lume", "def ten -> Int\n  10\nend\n")
write("many/packages/top/lume.toml", '[package]\nname = "top"\nversion = "1.0.0"\n[dependencies]\nbase = "0.3"\n')
write("many/packages/top/src/lib.lume", "import base\ndef twenty -> Int\n  base.ten * 2\nend\n")
commit("many")
run("git", "tag", "v9.0.0", cwd="many")
run("git", "remote", "add", "origin", url("many.git"), cwd="many")
run("git", "push", "-q", "origin", "HEAD", "v9.0.0", cwd="many")
for name in ("base", "top"):
    write(f"index/packages/{name}.toml", f'git = "{url("many.git")}#packages/{name}"\n')
commit("index")
expect("publish a folder", lume("publish", cwd="many/packages/base"), f"Published base 0.3.0 at {url('many.git')}#packages/base")
expect("publish a folder again", lume("publish", cwd="many/packages/base", ok=False), "base-v0.3.0 is already published")
lume("check", cwd="many/packages/top")
commit("many")
lume("publish", cwd="many/packages/top")
lume("new", "user", cwd=".")
expect("add a folder", lume("add", "top", cwd="user"), "Added top 1.0.0")
write("user/src/main.lume", "import top\nputs top.twenty\n")
expect("use a folder", lume("run", cwd="user"), "20\n")
expect("lock of a folder", read("user/lume.lock"), f'version = "0.3.0"\ngit = "{url("many.git")}#packages/base"')
shutil.rmtree(f"{tmp}/home")
expect("use a folder from the lock", lume("run", cwd="user"), "20\n")
if os.path.exists(f"{tmp}/home/packages/{[d for d in os.listdir(tmp + '/home/packages') if d.startswith('top')][0]}/README.md"):
    sys.exit("a package in a folder brings the rest of its repository")
for folder in ("../x", "", "/x", "-x", "a/../b"):
    expect(f"folder {folder}", lume("add", "base", "--git", f"{url('many.git')}#{folder}", cwd="user", ok=False), "has to end with the folder of a package")

# A package can need a newer Lume: those versions are left out.
this = run(LUME, "--version", cwd=".").split()[1]
expect("version of a new project", read("user/lume.toml"), f'lume = "{this}"')
def needs(version, lume):
    write("fresh/lume.toml", f'[package]\nname = "fresh"\nversion = "{version}"\nlume = "{lume}"\n')
    write("fresh/src/lib.lume", f'def version -> String\n  "{version}"\nend\n')
    commit("fresh")
    run("git", "tag", f"v{version}", cwd="fresh")
needs("0.2.0", "99.0.0")
lume("new", "old", cwd=".")
add = ("add", "fresh", "--git", url("fresh"))
expect("all need a newer one", lume(*add, cwd="old", ok=False), f"fresh 0.2.0 needs Lume 99.0.0, and this is {this}: update Lume")
needs("0.1.0", "0.1.0")
expect("the newest that works", lume(*add, cwd="old"), f"fresh 0.2.0 needs Lume 99.0.0, and this is {this}: using fresh 0.1.0")
write("old/lume.toml", read("old/lume.toml").replace('version = "0.1"', 'version = "*"'))
if (said := lume("update", cwd="old")).count("needs Lume") != 1:
    sys.exit(f"it says it once:\n{said}")
write("old/lume.lock", read("old/lume.lock").replace("0.1.0", "0.2.0").replace(run("git", "rev-parse", "v0.1.0", cwd="fresh").strip(), run("git", "rev-parse", "v0.2.0", cwd="fresh").strip()))
expect("the lock needs a newer one", lume("run", cwd="old", ok=False), "or try lume update fresh")
lume("update", "fresh", cwd="old")
lume("run", cwd="old")
write("old/lume.toml", read("old/lume.toml").replace(f'lume = "{this}"', 'lume = "99.0.0"'))
expect("the project needs a newer one", lume("run", cwd="old", ok=False), f"old 0.1.0 needs Lume 99.0.0, and this is {this}: update Lume\n")
shutil.rmtree(tmp)
