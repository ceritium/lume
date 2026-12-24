"""The programs that a program starts end with it: after a timeout and with Ctrl+C."""
import os, signal, subprocess, sys, tempfile, time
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
