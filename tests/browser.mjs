// The playground gives the output that the tests and the documentation expect. It needs
// site/public/lume.wasm, which site/wasm builds.  node tests/browser.mjs
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { availableParallelism } from "node:os";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import { Worker, isMainThread, parentPort } from "node:worker_threads";

const at = (path) => fileURLToPath(new URL("../" + path, import.meta.url));
const text = (path) => readFileSync(at(path), "utf8");

if (!isMainThread) {
  globalThis.fetch = async (name) => new Response(readFileSync(at("site/public/" + name)), { headers: { "content-type": "application/wasm" } });
  globalThis.postMessage = (data) => parentPort.postMessage(data);
  vm.runInThisContext(text("site/public/lume-worker.js"));
  parentPort.on("message", (data) => globalThis.onmessage({ data }));
} else {
  // They use what a page does not have: files, databases, other programs, time zones or threads.
  const absent = ["blocks", "constants", "json", "modules", "open_files", "process", "rescue", "sniff", "sql", "templates", "texts", "time", "times_in_rows", "transactions", "waiting"];
  const cases = [
    ["run", "puts 1 / 0\n", "error: line 1: division by zero\n"],
    ["run", "def f(n: Int) -> Int\n  f(n + 1) + 1\nend\nputs f(1)\n", "error: line 2: stack overflow\n"],
    ["run", "puts 9223372036854775807 + 1\n", "error: line 1: integer overflow\n"],
    ["run", "puts -9223372036854775807 - 2\n", "error: line 1: integer overflow\n"],
    ["run", "puts 4611686018427387904 * 2\n", "error: line 1: integer overflow\n"],
    ["run", "puts 4611686018427387904 * -2\n", "-9223372036854775808\n"],
    ["run", 'puts File.read("/etc/passwd")\n', "error: line 1: /etc/passwd: not found\n"],
    ["run", 'import process\nputs process.run(["ls"]).output\n', "error: line 2: this is not possible in a browser\n"],
    ["fmt", "puts( 1+2 )\n", "puts(1 + 2)\n"],
  ].map(([mode, code, want]) => ({ name: code.trim(), mode, code, want }));
  for (const file of readdirSync(at("tests")).filter((f) => f.endsWith(".lume"))) {
    const name = file.slice(0, -5);
    if (absent.includes(name) || !existsSync(at(`tests/${name}.out`))) continue;
    cases.push({ name, mode: "run", code: text(`tests/${file}`), want: text(`tests/${name}.out`) });
  }
  // The examples with a button to try them.
  const [, local] = text("site/public/site.js").match(/const local = \/(.*)\/m;/);
  for (const file of readdirSync(at("site/docs"))) {
    for (const [, code, want] of text(`site/docs/${file}`).matchAll(/```lume\n((?:(?!```)[\s\S])*)```\n\n```output\n([\s\S]*?)```/g)) {
      if (!new RegExp(local, "m").test(code)) cases.push({ name: `${file}: ${code}`, mode: "run", code, want });
    }
  }
  for (const file of readdirSync(at("site/samples"))) cases.push({ name: file, mode: "run", code: text(`site/samples/${file}`) });
  const total = cases.length;
  let failed = 0;
  const work = () => new Promise((done) => {
    const worker = new Worker(fileURLToPath(import.meta.url));
    let now;
    const next = () => {
      now = cases.shift();
      if (now) worker.postMessage([now.mode, now.code]);
      else worker.terminate().then(done);
    };
    worker.on("message", (data) => {
      if (data === "ready") return;
      if (now.want === undefined ? data.status !== 0 : data.output !== now.want) {
        failed++;
        console.log(`FAIL ${now.name}\n--- got:\n${data.output}--- want:\n${now.want ?? "no error"}`);
      }
      next();
    });
    next();
  });
  await Promise.all(Array.from({ length: Math.min(4, availableParallelism()) }, work));
  console.log(`${total - failed} of ${total} programs give the same in a page`);
  process.exit(failed || total < 50 ? 1 : 0);
}
