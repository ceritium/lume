# 72. FTP

Status: done

- [x] `packages/ftp`, in Lume on top of `net`, with TLS unless somebody says `insecure`.
- [x] Tested with a server of its own, with and without TLS, and by hand with pyftpdlib 2.2, which
  also asks for TLS in each file: 3 MB in both directions.
- [x] A name with a line of its own is an error, and not another command.
