# Publishing the site

The playground runs code of strangers, so it needs a server with nothing else in it and
without access to anything of yours. On a new Debian 12 or Ubuntu 24.04, as root:

    git clone https://github.com/ceritium/lume && cd lume
    site/deploy/setup lume.example.com

The same command updates it after a `git pull`. It needs ports 80 and 443 open, and the
domain pointing there: Caddy gets the certificate.

- `setup` installs Docker, [gVisor](https://gvisor.dev) and Caddy, and builds everything.
- `sandbox` runs each program in a container that is thrown away: gVisor in place of the
  kernel, no network, 5 seconds, 256 MB, one core and 64 KB of output. Four at a time.
- `python3 tests/playground.py https://lume.example.com` attacks it and checks that it holds.
  GitHub does it on a new server for each change of this folder.

`apt upgrade` brings new versions of gVisor: a hole in it is what would let someone out.
There is no limit of requests for each visitor.
