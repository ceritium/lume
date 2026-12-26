# ftp

A client of FTP with TLS (FTPS), for Lume.

```sh
lume add ftp
```

```ruby
import ftp

ftp.open("ftp.example.com", user: "me", password: env("FTP_PASSWORD") || "") do |f|
  f.enter("reports")
  f.list.each { |e| puts "#{e.name} #{e.size}" }
  File.write_bytes("today.csv", f.read("today.csv"))
  f.write("copy.csv", File.read_bytes("today.csv"))
end
```

Also `append`, `size`, `rename`, `delete`, `make_folder`, `delete_folder`, `folder`, `names`, and
`command("NOOP", 200)` for any other one.

- The password and the files go with TLS, or it is an error. For a server that does not have
  it, `insecure: true` says that anybody in the middle can read them.
- `list` needs a server with MLSD. The older ones have `names`.
- Each client is for one task. To use FTP in several, open it in each.
- Connections go always from here to the server (passive mode), and each file is whole in memory.
- It is not SFTP, which is another protocol, over SSH.
