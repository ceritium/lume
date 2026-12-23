// Runs a program in a worker, which the page can stop. The compiler asks for a few
// functions of WASI: here there are only a clock, random numbers, an input and an output.
const loaded = WebAssembly.compileStreaming(fetch("lume.wasm"));
// So that the page sees it.
loaded.catch((e) => setTimeout(() => { throw e; }));
const LIMIT = 65536;
const [OK, BADF, NOENT, NOSYS] = [0, 8, 44, 52];

const run = (module, mode, code) => {
  const input = new TextEncoder().encode(code);
  const args = ["lume", mode].map((a) => new TextEncoder().encode(a + "\0"));
  const text = new TextDecoder();
  let [memory, read, output, status] = [null, 0, "", 0];
  const view = () => new DataView(memory.buffer);
  const pieces = (at, count) => Array.from({ length: count }, (_, i) => new Uint8Array(memory.buffer, view().getUint32(at + 8 * i, true), view().getUint32(at + 8 * i + 4, true)));
  const exit = (code) => {
    status = code;
    throw exit;
  };
  const known = {
    args_sizes_get: (count, size) => (view().setUint32(count, args.length, true), view().setUint32(size, args.reduce((n, a) => n + a.length, 0), true), OK),
    args_get(list, at) {
      args.forEach((a, i) => {
        view().setUint32(list + 4 * i, at, true);
        new Uint8Array(memory.buffer).set(a, at);
        at += a.length;
      });
      return OK;
    },
    environ_sizes_get: (count, size) => (view().setUint32(count, 0, true), view().setUint32(size, 0, true), OK),
    environ_get: () => OK,
    clock_time_get: (id, _, at) => (view().setBigUint64(at, BigInt(Math.round((id ? performance.now() : Date.now()) * 1e6)), true), OK),
    random_get: (at, size) => (crypto.getRandomValues(new Uint8Array(memory.buffer, at, size)), OK),
    fd_read(fd, at, count, done) {
      if (fd) return BADF;
      let n = 0;
      for (const p of pieces(at, count)) {
        const some = input.subarray(read, read + p.length);
        p.set(some);
        read += some.length;
        n += some.length;
      }
      view().setUint32(done, n, true);
      return OK;
    },
    fd_write(fd, at, count, done) {
      let n = 0;
      for (const p of pieces(at, count)) {
        output += text.decode(p, { stream: true });
        n += p.length;
      }
      if (output.length > LIMIT) exit(1);
      view().setUint32(done, n, true);
      return OK;
    },
    // A pause is the only thing that programs wait for, and a worker cannot sleep.
    poll_oneoff(asked, happened, _, done) {
      const v = view();
      const until = performance.now() + Number(v.getBigUint64(asked + 24, true)) / 1e6;
      while (performance.now() < until);
      v.setBigUint64(happened, v.getBigUint64(asked, true), true);
      v.setUint32(happened + 8, 0, true);
      v.setUint32(done, 1, true);
      return OK;
    },
    fd_prestat_get: () => BADF,
    path_open: () => NOENT,
    proc_exit: exit,
  };
  const wasi = new Proxy(known, { get: (all, name) => all[name] ?? (() => NOSYS), has: () => true });
  const imports = {};
  for (const i of WebAssembly.Module.imports(module)) (imports[i.module] ??= {})[i.name] = wasi[i.name];
  const { exports } = new WebAssembly.Instance(module, imports);
  memory = exports.memory;
  try {
    exports._start();
  } catch (e) {
    if (e !== exit) [output, status] = [output + "error: this program is too much for a page\n", 1];
  }
  return { output, status };
};
onmessage = async ({ data: [mode, code] }) => {
  const module = await loaded;
  postMessage("ready");
  postMessage(run(module, mode, code));
};
