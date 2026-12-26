"""Fails when a program in leaks/ uses more memory than it should, or when its
memory grows with ten times as many iterations."""
import pathlib, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
LIMIT_MB = 10
MARGIN_MB = 1.5  # the arena grows in blocks of 1 MB, and some runs need one less
SLOW = {"memo": 8}  # it reaches its limit later, and does not grow after it
GROWS = {"string", "map"}  # what they keep gets longer on every turn
here = pathlib.Path(__file__).parent
lume = here / "../target/release/lume"
def peak(tmp, name, source):
    program = tmp / f"{name}.lume"
    program.write_text(source)
    subprocess.run([lume, "build", program, "-o", tmp / name], check=True)
    run = subprocess.run([tmp / "measure", tmp / name], capture_output=True, text=True, check=True)
    return int(run.stderr.split()[-1]) / 1024
def check(tmp, path):
    source = path.read_text()
    longer, found = re.subn(r"\b\d[\d_]*_000\b", lambda m: m[0] + "0", source)
    assert found == 1, f"{path} needs exactly one iteration count such as 200_000"
    once = peak(tmp, path.stem, source)
    more = None if path.stem in GROWS else peak(tmp, path.stem + "10", longer)
    return path.stem, once, more
with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    subprocess.run(["cc", "-O2", "-o", tmp / "measure", here / "measure.c"], check=True)
    with ThreadPoolExecutor(4) as pool:
        results = list(pool.map(lambda p: check(tmp, p), sorted((here / "leaks").glob("*.lume"))))
bad = False
for name, once, more in results:
    ok = once < LIMIT_MB and (more is None or more < once + SLOW.get(name, MARGIN_MB))
    bad |= not ok
    print(f"{'ok  ' if ok else 'FAIL'}  {name:8} {once:6.1f} MB" + (f"   x10 {more:6.1f} MB" if more else ""))
sys.exit(bad)
