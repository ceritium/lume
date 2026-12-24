# Index of packages

`lume add NAME` looks here for `NAME.toml`, which says where the package lives:

    git = "https://github.com/you/name"
    git = "https://github.com/you/many#packages/name"    # or in a folder of a repository

To add yours, publish a version with `lume publish` and open a pull request with
its file. Names are given in order of arrival. New versions need no changes here.

## web

Its code is here, in `packages/web`, so that it changes together with the language. To publish
a version, change it in its `lume.toml`, merge, and from the root of an updated `main`:

    packages/publish-web

## Others

They live in this repository, each with its own versions, such as the tag `ar-v0.1.0`. To publish
one, change its version, merge, and from its folder in an updated `main`:

    lume publish

- `packages/ar` saves structs as rows of a database, as Active Record.
- `packages/mail` sends emails.
- `packages/ftp` reads and writes files in an FTP server, with TLS.
- `packages/csv` reads and writes CSV.
- `packages/redis` is a client of Redis and Valkey.
- `packages/zip` reads and writes zip files.
- `packages/image` reads, changes and writes PNG and JPEG images.
