"""Prints wall time and peak memory of each program (best time of N runs)."""
import os, subprocess
subprocess.run(["cc", "-O2", "-o", "/tmp/measure", "measure.c"], check=True)
def measure(cmd, runs=3, env=None):
    best, rss, out = 1e9, 0, []
    for _ in range(runs):
        p = subprocess.run(["/tmp/measure", *cmd], capture_output=True, text=True, check=True, env={**os.environ, **(env or {})})
        *out, last = (p.stdout + p.stderr).splitlines()
        secs, kb = last.split()
        best, rss = min(best, float(secs)), max(rss, int(kb))
    return best, rss / 1024, out
lume = "../target/release/lume"
for name, go in [("fib", "gofib"), ("orders", "goorders"), ("requests", "goreqs"), ("hello", "gohello")]:
    subprocess.run([lume, "build", f"{name}.lume", "-o", f"/tmp/{name}_lume"], check=True)
    subprocess.run(["go", "build", "-o", f"/tmp/{name}_go", f"{go}/main.go"], check=True)
    for label, cmd, runs in [("lume", [f"/tmp/{name}_lume"], 3), ("go", [f"/tmp/{name}_go"], 3), ("ruby", ["ruby", f"{name}.rb"], 1)]:
        t, mb, out = measure(cmd, runs)
        print(f"{name:9} {label:10} {t:7.2f} s {mb:7.1f} MB  {out}", flush=True)
subprocess.run([lume, "build", "primes.lume", "-o", "/tmp/primes_lume"], check=True)
for prog in ["primes", "requests"]:
    for n in ["1", "2"]:
        t, mb, out = measure([f"/tmp/{prog}_lume"], 3, {"LUME_THREADS": n})
        print(f"{prog:9} {n} thread(s) {t:6.2f} s {mb:7.1f} MB  {out}")
