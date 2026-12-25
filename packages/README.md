# Index of packages

`lume add NAME` looks here for `NAME.toml`, which says where the package lives:

```toml
git = "https://github.com/you/name"
git = "https://github.com/you/many#packages/name"    # or in a folder of a repository
```

To add yours, publish a version with `lume publish` and open a pull request with
its file. Names are given in order of arrival. New versions need no changes here.

## Those of this repository

Their code is here, so that it changes together with the language, and each one has its own
versions, such as the tag `ar-v0.1.0`. To publish one, change its version, merge, and from its
folder in an updated `main`:

```sh
lume publish
```

If it needs something new of Lume, publish that Lume first and write it in its `lume = "0.1.3"`.

- `packages/web` is a small web framework.
- `packages/ar` saves structs as rows of a database, as Active Record.
- `packages/mvc` has models that check themselves before they are saved, on top of `ar`, and their
  forms, routes and controllers. It will be a framework in the style of Rails.
- `packages/i18n` finds the language of each visitor of a website.
- `packages/mail` sends emails.
- `packages/ftp` reads and writes files in an FTP server, with TLS.
- `packages/csv` reads and writes CSV.
- `packages/redis` is a client of Redis and Valkey.
- `packages/zip` reads and writes zip files.
- `packages/image` reads, changes and writes PNG and JPEG images.
