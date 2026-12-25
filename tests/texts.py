"""What the compiler says of texts that are wrong, and where they work."""
import os, subprocess, sys, tempfile
LUME = os.path.abspath("../target/release/lume")
USE = 'require "./locales" as Texts\nputs Texts.new("es").posts.hello(name: "Ana")\n'
EN = '{"posts": {\n  "hello": "Hello %{name}",\n  "count": {"one": "one", "other": "%{count}"}\n}}'
ES = '{"posts": {\n  "hello": "Hola %{name}",\n  "count": {"one": "uno", "other": "%{count}"}\n}}'

def run(files, *command, stdin=None):
    with tempfile.TemporaryDirectory() as tmp:
        for name, text in files.items():
            os.makedirs(os.path.dirname(f"{tmp}/{name}"), exist_ok=True)
            with open(f"{tmp}/{name}", "w") as f:
                f.write(text)
        r = subprocess.run([LUME, *command], cwd=tmp, input=stdin or "", capture_output=True, text=True)
        return r.stdout + r.stderr

bad = 0
def check(what, got, want, whole=False):
    global bad
    if got != want if whole else want not in got:
        print(f"{what}\n  want: {want}\n  got:  {got}")
        bad = 1

def texts(es=ES, en=EN, main=USE):
    return run({"locales/es.json": es, "locales/en.json": en, "main.lume": main}, "run", "main.lume")

check("both", texts(), "Hola Ana\n", whole=True)

# Uses of the texts that are wrong.
for code, want in [
    ("posts.helo", "main.lume: line 2: Texts_Posts has no method 'helo'"),
    ("posts.hello", "main.lume: line 2: hello is missing 'name: String'"),
    ("posts.hello(nme: \"x\")", "line 2: hello has no parameter 'nme'"),
    ("posts.hello(name: \"x\".to_i)", "line 2: "),
    ("posts.count(\"2\")", "line 2: expected Int, found String"),
]:
    check(code, texts(main=f'require "./locales" as Texts\nputs Texts.new("es").{code}\n'), want)

# Spanish texts that are wrong, where each error is in its line.
for es, want in [
    ('{"posts": {\n  "hello": "Hola %{name}"\n}}', "en.json: line 3: posts.count is in en.json and not in es.json"),
    (ES.replace('"hello"', '"hola"'), "en.json: line 2: posts.hello is in en.json and not in es.json"),
    (ES.replace('{"posts"', '{\n"more": "x", "posts"'), "es.json: line 2: more is in es.json and not in en.json"),
    (ES.replace("%{name}", "%{nombre}"), "es.json: line 2: posts.hello has %{nombre} in es.json and not in en.json"),
    (ES.replace("%{name}", ""), "es.json: line 2: posts.hello has %{name} in en.json and not in es.json"),
    (ES.replace("%{name}", "%{name"), "es.json: line 2: %{ needs a name"),
    (ES.replace("%{name}", "%{Name}"), "es.json: line 2: %{ needs a name"),
    (ES.replace('{"one": "uno", "other": "%{count}"}', '"x"'), "es.json: line 3: posts.count is a text for each number in en.json and a text in es.json"),
    (ES.replace('"Hola %{name}"', '{"a": "x"}'), "es.json: line 2: posts.hello is a text in en.json and a group in es.json"),
    (ES.replace('"one"', '"few"'), "es.json: line 3: posts.count has a text for each number of things, so it only has: one, other"),
    (ES.replace('"count"', '"hello"'), "es.json: line 3: 'hello' is repeated"),
    (ES.replace('"Hola %{name}"', "3"), "es.json: line 2: 'hello' has to be a text"),
    (ES.replace('",\n', '"\n'), "es.json: line 3: expected ',', found '\"'"),
    (ES.replace('%{name}"', "%{name}"), "es.json: line 2: this text does not end"),
    (ES.replace("Hola", "\\x"), "es.json: line 2: after \\ goes one of"),
    (ES.replace("Hola", "\\ud83d"), "es.json: line 2: \\u has half of a character"),
    (ES[:-1], "es.json: line 4: expected ',', found the end of the file"),
    (ES + " x", "es.json: line 4: there is something after the last }"),
    ("", "es.json: line 1: expected '{', found the end of the file"),
]:
    check(es, texts(es), want)
for key in ("New", "new-post", "end", "a?", ""):
    file = '{"%s": "x"}' % key
    check(key, texts(file, file), f"en.json: line 1: '{key}' cannot be the name of a text")

# The folder.
for files, want in [
    ({}, "main.lume: line 1: cannot read locales"),
    ({"locales/README.md": ""}, "main.lume: line 1: locales has no texts: it needs a file for each language"),
    ({"locales/es_ES.json": "{}"}, "main.lume: line 1: locales/es_ES.json has to be called as its language"),
]:
    check(want, run({**files, "main.lume": USE}, "run", "main.lume"), want)
check("a path", texts(main='require "locales" as Texts\n'), "line 1: the path of a file starts with ./")
check("a name", texts(main='require "./locales" as texts\n'), "line 1: expected a name for the type")
check("twice", texts(main='require "./locales" as Texts\nstruct Texts\nend\n'), "'Texts' is already defined")

check("fmt", run({}, "fmt", "-", stdin='require   "./locales"   as Texts\n'), 'require "./locales" as Texts\n', whole=True)
files = {"locales/es.json": ES, "main.lume": 'require "./locales" as Texts\nt = Texts.new("es")\n'}
check("console", run(files, "console", "main.lume", stdin="t.posts.count(1)\nt.posts.count(3)\n"), '=> "uno"\n=> "3"')

# A package with texts of its own, which do not mix with those of the program.
got = run({
    "app/lume.toml": '[package]\nname = "app"\nversion = "0.1.0"\n[dependencies]\nwords = { path = "../words" }\n',
    "app/src/main.lume": 'import words\nrequire "../locales" as Texts\nputs Texts.new("es").a, words.a("es")\n',
    "app/locales/es.json": '{"a": "app"}',
    "words/lume.toml": '[package]\nname = "words"\nversion = "0.1.0"\n',
    "words/src/lib.lume": 'require "../locales" as Texts\n\ndef a(language: String) -> String\n  Texts.new(language).a\nend\n',
    "words/locales/es.json": '{"a": "words"}',
}, "run", "app/src/main.lume")
check("a package", got, "app\nwords\n", whole=True)
sys.exit(bad)
