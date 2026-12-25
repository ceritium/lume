"""Every program gets the same style back after its indentation and spaces are lost."""
import pathlib, random, re, subprocess, sys, tempfile

root = pathlib.Path(__file__).resolve().parent.parent
lume = root / "target/release/lume"
random.seed(1)


def fmt(src):
    r = subprocess.run([lume, "fmt", "-"], input=src, capture_output=True, text=True)
    return r.stdout if r.returncode == 0 else r.stderr


def untidy(src):
    out, end = [], None
    for line in src.split("\n"):
        # The lines of a <<~NAME text keep their indentation, which is part of it.
        if end:
            end = None if line.strip() == end else end
            out.append(line)
            continue
        text = line.strip()
        if text and '"' not in text and "#" not in text:
            text = re.sub(r"(?<=[\w)\]}]), ", lambda _: random.choice([",", " , ", ",   "]), text)
            text = re.sub(r" (=|==|\+|=>|&&) ", lambda m: random.choice([m[1], f"  {m[1]} "]), text)
        out.append(" " * random.randrange(9) + text + " " * random.randrange(3) if text else "\n" * random.randrange(3))
        if m := re.search(r"<<~([A-Z]\w*)", line):
            end = m[1]
    return "\n".join(out)


bad = 0
got = fmt((root / "tests/untidy.txt").read_text())
if got != (root / "tests/fmt.lume").read_text():
    print("tests/untidy.txt should give tests/fmt.lume:", got, sep="\n")
    bad = 1
for name in subprocess.run(["git", "ls-files", "*.lume"], cwd=root, capture_output=True, text=True).stdout.split():
    src = (root / name).read_text()
    if fmt(src) != src:
        print(name, "is not in the style of lume fmt")
        bad = 1
    # A text in quotes with several lines would change.
    elif not re.search(r'^[^"#]*"[^"]*$', src, re.M) and fmt(untidy(src)) != src:
        print(name, "gives another style when it is untidy")
        bad = 1
with tempfile.TemporaryDirectory() as tmp:
    file = pathlib.Path(tmp, "main.lume")
    file.write_text("""macro has(row: Row)
  def row_text -> String
    <<~TEXT
      row #{row_id} #{Row.name} of #{Self.name}
    TEXT
  end

  row_id: Int = 0
end

struct Dog
end

struct House
  has dog: Dog
end
""")
    want = """# has dog: Dog
def dog_text -> String
  <<~TEXT
    row #{dog_id} #{Dog.name} of #{House.name}
  TEXT
end

dog_id: Int = 0

"""
    got = subprocess.run([lume, "expand", file], capture_output=True, text=True).stdout
    if got != want:
        print("lume expand should give:", want, "and gives:", got, sep="\n")
        bad = 1
sys.exit(bad)
