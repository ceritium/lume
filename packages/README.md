# Index of packages

`lume add NAME` looks here for `NAME.toml`, which says where the package lives:

    git = "https://github.com/you/name"

To add yours, publish a version with `lume publish` and open a pull request with
its file. Names are given in order of arrival. New versions need no changes here.

## web

Its code is here, in `packages/web`, so that it changes together with the language. To publish
a version, change it in its `lume.toml`, merge, and from the root of an updated `main`:

    packages/publish-web

## mail

It writes emails and sends them, in `packages/mail`. It has no repository of its own yet, so it
is not in the index.
