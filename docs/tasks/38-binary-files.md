# 38. Files that are not text

Status: done

What a program needs to keep the images of others: get one without filling the disk, know
what it is, and send it to a storage service.

- [x] `http.download` and `http.get` take `max`, the largest body in bytes. A larger one is
      an error and leaves no file, also when the server does not say its size.
- [x] `http.upload(url, path)` sends a file as it reads it, with PUT or another verb.
- [x] `File.hex(path, size)` has the first bytes, and `http.sniff(path)` says what they are:
      PNG, JPEG, GIF, WebP, AVIF, BMP, icons and PDF.
- [x] The general definition of done in `AGENTS.md`.
