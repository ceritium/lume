// Colors the code, and runs what is in the editor.
{
  const home = new URL(".", document.currentScript.src).href;
  // Examples that need files or a database, which a page does not have.
  const local = /\bFile\.|^import (net|sql)$/m;
  const words = "def end struct enum interface macro memo include if elsif else unless then case when while do begin rescue return next break yield spawn parallel require import raise puts test assert self true false nil".split(" ");
  const parts = /(#(?!\{)[^\n]*)|(<<~([A-Z]+)[\s\S]*?\n\s*\3\b|"(?:\\.|#\{[^}]*\}|[^"\\])*")|\b(0x[\da-fA-F_]+|0b[01_]+|\d[\d_]*(?:\.\d+)?)\b|\b([A-Z]\w*)|([a-z_]\w*[?!]?)/g;
  const add = (box, text, name) => {
    if (!name) return box.append(text);
    const span = document.createElement("span");
    span.className = name;
    span.textContent = text;
    box.append(span);
  };
  const lume = (box, code) => {
    let at = 0;
    for (const m of code.matchAll(parts)) {
      const defined = /\bdef (self\.)?$/.test(code.slice(Math.max(0, m.index - 10), m.index));
      const field = code[m.index - 1] === "." || code[m.index + m[0].length] === ":";
      const name = m[1] ? "c" : m[2] ? "s" : m[4] ? "n" : m[5] ? "t" : defined ? "f" : words.includes(m[6]) && !field ? "k" : "";
      if (!name) continue;
      box.append(code.slice(at, m.index));
      at = m.index + m[0].length;
      if (name !== "s") {
        add(box, m[0], name);
        continue;
      }
      for (const piece of m[0].split(/(#\{[^}]*\})/)) {
        if (!piece.startsWith("#{")) {
          add(box, piece, "s");
          continue;
        }
        add(box, "#{", "s");
        lume(box, piece.slice(2, -1));
        add(box, "}", "s");
      }
    }
    box.append(code.slice(at));
  };
  // What the console shows: its marks, and the code and the values after them.
  const session = (box, code) => {
    for (const line of code.split(/(?<=\n)/)) {
      const [, mark, rest] = line.match(/^(> |\. |=> |\$ )?([\s\S]*)$/);
      if (mark) add(box, mark, "c");
      if (mark === "$ ") box.append(rest);
      else lume(box, rest);
    }
  };
  // A template: the code can be in the middle of a tag or of an attribute.
  const template = (box, code) => {
    let tag = false;
    let quoted = false;
    for (const piece of code.split(/(<%[\s\S]*?%>)/)) {
      const inside = piece.match(/^(<%(?:#|==?)?)([\s\S]*)(%>)$/);
      if (inside) {
        add(box, inside[1], "c");
        lume(box, inside[2]);
        add(box, inside[3], "c");
        continue;
      }
      for (const [text] of piece.matchAll(/<\/?[\w-]+|"|>|[\w-]+|[^\w"<>-]+|[<-]/g)) {
        if (quoted) {
          add(box, text, "s");
          quoted = text !== '"';
        } else if (text[0] === "<" && text.length > 1) {
          add(box, text, "k");
          tag = true;
        } else if (tag && text === ">") {
          add(box, text, "k");
          tag = false;
        } else if (tag && text === '"') {
          add(box, text, "s");
          quoted = true;
        } else add(box, text, tag && /\w/.test(text) ? "t" : "");
      }
    }
  };
  const shell = (box, code) => {
    for (const piece of code.split(/(#.*)/)) add(box, piece, piece[0] === "#" ? "c" : "");
  };
  const languages = { lume, ruby: lume, console: session, elume: template, sh: shell };
  const color = (box, code, language = lume) => {
    box.textContent = "";
    language(box, code);
    box.append("\n");
  };

  const encode = (text) => btoa(String.fromCharCode(...new TextEncoder().encode(text))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=/g, "");
  const decode = (text) => new TextDecoder().decode(Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0)));
  const link = (code) => home + "play#" + encode(code);

  for (const box of document.querySelectorAll("code[class^=language-]")) {
    const language = languages[box.className.slice("language-".length)];
    if (!language) continue;
    const code = box.textContent;
    const pre = box.parentElement;
    const output = pre.nextElementSibling;
    color(box, code.replace(/\n$/, ""), language);
    if (!output?.querySelector("code.language-output")) continue;
    const sample = document.createElement("div");
    sample.className = "sample";
    pre.before(sample);
    output.className = "result";
    sample.append(pre, output);
    if (local.test(code)) continue;
    const a = document.createElement("a");
    Object.assign(a, { className: "try", href: link(code), textContent: "Try it" });
    sample.append(a);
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
    // The program of the address, as the examples and the links of others have it.
    const open = () => {
      if (location.hash.length > 1) {
        try {
          input.value = decode(location.hash.slice(1));
          state.textContent = output.textContent = "";
        } catch {
          state.textContent = "This link is not complete.";
        }
      }
      for (const a of document.querySelectorAll(".samples a")) a.setAttribute("aria-current", a.hash === location.hash);
      paint();
    };
    if (document.body.classList.contains("play")) {
      addEventListener("hashchange", open);
      open();
    } else paint();
    input.addEventListener("input", paint);

    // The compiler, in a worker that can be stopped. It is only loaded when it is needed.
    const SECONDS = 10;
    let worker;
    const ask = async (mode) => {
      run.disabled = format.disabled = true;
      let timer;
      try {
        return await new Promise((resolve, reject) => {
          if (!worker) {
            state.textContent = "Loading the compiler…";
            worker = new Worker(home + "lume-worker.js");
          }
          worker.onerror = () => reject("The compiler did not load. Try again in a moment.");
          worker.onmessage = ({ data }) => {
            if (data !== "ready") return resolve(data);
            state.textContent = mode === "run" ? "Running…" : "";
            timer = setTimeout(() => reject(`error: it took more than ${SECONDS} seconds`), SECONDS * 1000);
          };
          worker.postMessage([mode, input.value]);
        });
      } catch (output) {
        worker.terminate();
        worker = null;
        return { output, status: 1 };
      } finally {
        clearTimeout(timer);
        run.disabled = format.disabled = false;
        state.textContent = "";
      }
    };
    const start = async () => {
      if (run.disabled) return;
      const answer = await ask("run");
      output.textContent = answer.output || "It finished without writing anything.";
    };
    run.addEventListener("click", start);
    format.addEventListener("click", async () => {
      const answer = await ask("fmt");
      if (answer.status === 0) {
        input.value = answer.output;
        paint();
      } else output.textContent = answer.output;
    });
    share.addEventListener("click", async () => {
      const url = link(input.value);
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
        const opens = /^\s*(memo def|def|struct|enum|interface|macro|if|unless|while|case|begin|else|elsif|when)\b|\bdo(\s*\|[^|]*\|)?\s*$/.test(line) && !/\bend\s*$|\bthen\b/.test(line);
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
