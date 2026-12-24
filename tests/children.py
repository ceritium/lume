"""The programs that a program starts end with it: after a timeout and with Ctrl+C."""
import concurrent.futures, os, signal, subprocess, sys, tempfile, time
# What runs in the background of a script ignores Ctrl+C, and so do its programs.
signal.signal(signal.SIGINT, signal.SIG_DFL)
lume = os.path.abspath("../target/release/lume")
tmp = tempfile.TemporaryDirectory(prefix="lume-process-")
def alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
def ends(pid):
    end = time.time() + 5
    while alive(pid) and time.time() < end:
        time.sleep(0.02)
    if alive(pid):
        os.kill(pid, signal.SIGKILL)
        return False
    return True
def child(path):
    """The number that the shell wrote."""
    end = time.time() + 20
    while time.time() < end:
        if os.path.exists(path) and (text := open(path).read()).endswith("\n"):
            return int(text)
        time.sleep(0.02)
    sys.exit("the program did not start")
with open(tmp.name + "/p.lume", "w") as f:
    f.write('''import process
begin
  process.run(["sh", "-c", "sh -c 'echo $$ > #{arguments[0]}; exec sleep 60'; true"], timeout: (arguments[1].to_i || 0).to_f)
rescue => e
  puts e
end
''')
one, two = tmp.name + "/one", tmp.name + "/two"
r = subprocess.run([lume, "run", tmp.name + "/p.lume", one, "1"], capture_output=True, text=True, timeout=30)
assert r.stdout == "sh: it took too long\n", r
assert ends(child(one)), "it goes on after the timeout"
# A terminal sends the signal to the group of the program that it shows.
p = subprocess.Popen([lume, "run", tmp.name + "/p.lume", two, "50"], start_new_session=True)
pid = child(two)
os.killpg(p.pid, signal.SIGINT)
assert p.wait(10) == -signal.SIGINT, p.returncode
assert ends(pid), "it goes on after Ctrl+C"
# Also while the program starts, when nobody has written down its number yet.
with open(tmp.name + "/q.lume", "w") as f:
    f.write('import process\nprocess.run(["sleep", arguments[0]], timeout: 90.0)\n')
subprocess.run([lume, "build", tmp.name + "/q.lume", "-o", tmp.name + "/q"], check=True)
base, count = 100_000 + os.getpid() * 1000, 600
def interrupted(i):
    p = subprocess.Popen([tmp.name + "/q", str(base + i)], start_new_session=True)
    time.sleep(i % 150 * 0.00004)
    p.send_signal(signal.SIGINT)
    assert p.wait(10) == -signal.SIGINT, p.returncode
with concurrent.futures.ThreadPoolExecutor(4) as e:
    list(e.map(interrupted, range(count)))
time.sleep(0.3)
left = []
for line in subprocess.check_output(["ps", "-axo", "pid=,args="], text=True).splitlines():
    words = line.split()
    if len(words) == 3 and words[1].endswith("sleep") and words[2].isdigit() and base <= int(words[2]) < base + count:
        left.append(int(words[0]))
for pid in left:
    os.kill(pid, signal.SIGKILL)
assert not left, f"{len(left)} programs go on after Ctrl+C"
