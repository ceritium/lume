# 74. What functions touch

Status: done

Somebody who reads code that an agent wrote wants to know first what it can do outside.

- [x] `lume touches` lists the functions that reach files, the network, databases, programs or
  the environment, through any other function, block or default value, and what each package can.
- [x] A test asks for the kind of each new function of the runtime.

It does not change the language. The next step could be a limit for each package in `lume.toml`,
which would be an error when an update reaches something new.
