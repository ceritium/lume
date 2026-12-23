"""What a visitor can do in the playground of a site that runs, with its address:
python3 tests/playground.py http://localhost"""
import concurrent.futures, json, sys, time, urllib.request
site = sys.argv[1]
bad = 0


def ask_once(code, path="/run"):
    req = urllib.request.Request(site + path, code.encode(), {"x-lume": "1"})
    with urllib.request.urlopen(req, timeout=30) as res:
        return json.load(res)


def ask(code, path="/run"):
    """Waits when these are too many for a minute."""
    while "many programs for a minute" in (got := ask_once(code, path))["output"]:
        time.sleep(5)
    return got


def expect(name, got, good):
    global bad
    print("ok   " if good else "FAIL ", name, "" if good else repr(got)[:500], flush=True)
    bad += not good


def program(*lines):
    return 'import process\nres = process.run([%s])\nputs res.output + res.errors\n' % ", ".join(f'"{x}"' for x in lines)


got = ask("puts (1..1000).par_map { |n| n * 2 }.sum")["output"]
expect("runs", got, got == "1001000\n")
got = ask("puts   1+1", "/format")
expect("formats", got, got["code"] == "puts 1 + 1\n")
got = ask("puts (", "/format")
expect("format error", got, got["code"] == "" and "line 1" in got["output"])
got = ask("puts 1 / 0")["output"]
expect("error", got, got == "error: line 1: division by zero\n")

got = ask(program("cat", "/proc/version"))["output"]
expect("the kernel is gVisor", got, "gvisor" in got)
got = ask(program("id", "-u"))["output"]
expect("not root", got, got.strip() == "65534")
got = ask('import http\nputs http.get("http://1.1.1.1/", timeout: 3.0).status')["output"]
expect("no network", got, got.startswith("error:"))
got = ask(program("cat", "/proc/net/dev"))["output"]
expect("no network card", got, "eth0" not in got)
got = ask('File.write("/usr/x", "x")')["output"]
expect("no disk", got, got.startswith("error:"))
got = ask('puts File.exists?("/var/run/docker.sock")')["output"]
expect("no docker", got, got == "false\n")
got = ask(program("env"))["output"]
expect("no secrets", got, {x.split("=")[0] for x in got.split()} <= {"PATH", "HOSTNAME", "HOME", "LUME_THREADS", "PWD", "OLDPWD", "SHLVL", "_"})
ask('File.write("/tmp/left", "x")')
got = ask('puts File.exists?("/tmp/left")')["output"]
expect("nothing stays", got, got == "false\n")

start = time.time()
got = ask("while true\nend")["output"]
expect("time", (got, time.time() - start), "more than 5 seconds" in got and time.time() - start < 12)
got = ask('text = "x"\nwhile true\n  text = text + text\nend')["output"]
expect("memory", got, "error" in got)
got = ask('while true\n  puts "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"\nend')["output"]
expect("output", len(got), 60_000 < len(got) < 70_000)
got = ask('File.write("/tmp/x", "a")\nwhile true\n  File.append("/tmp/x", "%s")\nend' % ("a" * 10_000))["output"]
expect("files", got, got.startswith("error:"))
got = ask(program("sh", "-c", ":(){ :|:& };:"))["output"]
got = ask("puts 1")["output"]
expect("alive after a fork bomb", got, got == "1\n")

with concurrent.futures.ThreadPoolExecutor(12) as pool:
    got = [r["output"] for r in pool.map(ask, ["puts 1"] * 12)]
expect("many at once", got, set(got) <= {"1\n", "There are many people here now. Try again in a moment.\n"} and got.count("1\n") >= 4)
got = [ask_once("puts 1", "/format")["output"] for _ in range(21)]
expect("a limit for each visitor", got, "many programs for a minute" in got[-1])
sys.exit(bool(bad))
