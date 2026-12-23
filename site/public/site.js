// Colors the code, and runs what is in the editor.
{
  const words = "def end struct enum interface if elsif else unless then case when while do begin rescue return next break yield spawn parallel require import raise puts test assert self true false nil".split(" ");
  const parts = /(#(?!\{)[^\n]*)|(<<~([A-Z]+)[\s\S]*?\n\s*\3\b|"(?:\\.|#\{[^}]*\}|[^"\\])*")|\b(\d[\d_]*(?:\.\d+)?)\b|\b([A-Z]\w*)|([a-z_]\w*[?!]?)/g;
  const color = (box, code) => {
    box.textContent = "";
    let at = 0;
    const add = (text, name) => {
      const span = document.createElement("span");
      span.className = name;
      span.textContent = text;
      box.append(span);
    };
    for (const m of code.matchAll(parts)) {
      const defined = /\bdef (self\.)?$/.test(code.slice(Math.max(0, m.index - 10), m.index));
      const field = code[m.index - 1] === "." || code[m.index + m[0].length] === ":";
      const name = m[1] ? "c" : m[2] ? "s" : m[4] ? "n" : m[5] ? "t" : defined ? "f" : words.includes(m[6]) && !field ? "k" : "";
      if (!name) continue;
      box.append(code.slice(at, m.index));
      add(m[0], name);
      at = m.index + m[0].length;
    }
    box.append(code.slice(at) + "\n");
  };

  const encode = (text) => btoa(String.fromCharCode(...new TextEncoder().encode(text))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=/g, "");
  const decode = (text) => new TextDecoder().decode(Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0)));
  const link = (code) => "/play#" + encode(code);

  for (const box of document.querySelectorAll("code.language-lume, code.language-ruby")) {
    const code = box.textContent;
    const pre = box.parentElement;
    const output = pre.nextElementSibling;
    color(box, code.replace(/\n$/, ""));
    if (!output?.querySelector("code.language-output")) continue;
    const sample = document.createElement("div");
    sample.className = "sample";
    pre.before(sample);
    output.className = "result";
    const a = document.createElement("a");
    Object.assign(a, { className: "try", href: link(code), textContent: "Try it" });
    sample.append(pre, output, a);
  }

  const input = document.querySelector("#code");
  if (input) {
    const [run, format, share, state, output] = ["run", "format", "share", "state", "output"].map((id) => document.getElementById(id));
    const shown = document.querySelector(".code code");
    const paint = () => color(shown, input.value);
    const insert = (text) => {
      input.setRangeText(text, input.selectionStart, input.selectionEnd, "end");
      paint();
    };
    if (document.body.classList.contains("play") && location.hash.length > 1) {
      try {
        input.value = decode(location.hash.slice(1));
      } catch {
        state.textContent = "This link is not complete.";
      }
    }
    paint();
    input.addEventListener("input", paint);

    const ask = async (path) => {
      run.disabled = format.disabled = true;
      state.textContent = path === "/run" ? "Running…" : "";
      try {
        const res = await fetch(path, { method: "POST", headers: { "x-lume": "1" }, body: input.value });
        if (!res.ok) throw new Error(res.status);
        return await res.json();
      } catch {
        return { output: "The server does not answer. Try again in a moment." };
      } finally {
        run.disabled = format.disabled = false;
        state.textContent = "";
      }
    };
    const start = async () => {
      if (run.disabled) return;
      const answer = await ask("/run");
      output.textContent = answer.output || "It finished without writing anything.";
    };
    run.addEventListener("click", start);
    format.addEventListener("click", async () => {
      const answer = await ask("/format");
      if (answer.code) {
        input.value = answer.code;
        paint();
      } else output.textContent = answer.output;
    });
    share.addEventListener("click", async () => {
      const url = location.origin + link(input.value);
      try {
        await navigator.clipboard.writeText(url);
        state.textContent = "Copied.";
      } catch {
        location.href = url;
      }
    });
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault();
        start();
      } else if (e.key === "Enter") {
        e.preventDefault();
        const line = input.value.slice(0, input.selectionStart).split("\n").pop();
        const opens = /^\s*(def|struct|enum|interface|if|unless|while|case|begin|else|elsif|when)\b|\bdo(\s*\|[^|]*\|)?\s*$/.test(line) && !/\bend\s*$|\bthen\b/.test(line);
        insert("\n" + line.match(/^ */)[0] + (opens ? "  " : ""));
      } else if (e.key === "Escape") {
        // So that the keyboard can leave: Tab writes spaces.
        run.focus();
      } else if (e.key === "Tab" && !e.shiftKey) {
        e.preventDefault();
        insert("  ");
      }
    });
  }
}
