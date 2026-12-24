# 110. `web` is published from this repository

Status: done

It was the only package with a repository of its own, which was a copy of `packages/web`.

- [x] The index says `https://github.com/ceritium/lume#packages/web`, and its versions are
  tags such as `web-v0.2.1`. There is no `packages/publish-web`.
- [x] A project with `web` 0.2.0 from `ceritium/lume-web` in its lock works as before, and
  `lume update web` moves it here. So that repository has to stay.

Lume 0.1.1 and before cannot use packages in folders, so they cannot add `web`.
