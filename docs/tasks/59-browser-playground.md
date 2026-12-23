# 59. A playground without a server

Status: done

- [x] The compiler works in WebAssembly without changes to the code generator.
- [x] The website runs and formats programs in a worker, which stops after 10 seconds.
- [x] `tests/browser.mjs` runs the test programs and the examples of the documentation there.
- [x] The server for code of strangers is gone: sandbox, setup and their tests.

The compiler is 5 MB, or 1.1 MB compressed, and is loaded with the first program.
`fib(32)` takes 1 s there, 0.02 s in native code and 0.25 s in Ruby (Apple M1, Node 24).
