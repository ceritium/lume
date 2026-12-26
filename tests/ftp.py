"""The package `ftp` with a server: with TLS, without it, and with the older commands."""
import os, re, socket, ssl, subprocess, sys, tempfile, threading, time
root = os.path.abspath("..")
lume = root + "/target/release/lume"
tmp = tempfile.TemporaryDirectory(prefix="lume-ftp-")
os.chdir(tmp.name)
def openssl(*args):
    subprocess.run(["openssl", *args], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
with open("ca.cnf", "w") as f:
    f.write("[req]\ndistinguished_name=dn\nx509_extensions=ca\nprompt=no\n[dn]\nCN=Lume test\n[ca]\nbasicConstraints=critical,CA:TRUE\n"
            "[leaf]\nbasicConstraints=CA:FALSE\nsubjectAltName=DNS:localhost\n")
openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "2", "-config", "ca.cnf")
openssl("req", "-newkey", "rsa:2048", "-nodes", "-keyout", "leaf.key", "-out", "leaf.csr", "-config", "ca.cnf")
openssl("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "leaf.pem", "-days", "2", "-extfile", "ca.cnf", "-extensions", "leaf")
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain("leaf.pem", "leaf.key")
log = []
def talk(s, offers, modern, files):
    listener, private, old = None, False, None
    f = s.makefile("rb")
    say = lambda text: s.sendall(text.encode() + b"\r\n")
    def transfer(data=None):
        say("150 here it goes")
        c = listener.accept()[0]
        if private:
            c = context.wrap_socket(c, server_side=True)
        got = b""
        if data is None:
            # What TLS sent after its start is not read by then, and closing must not lose the file.
            time.sleep(0.2)
            while part := c.recv(65536):
                got += part
        else:
            c.sendall(data)
            if private:
                c.unwrap()
        c.close()
        say("226 done")
        return got
    try:
        s.sendall("220-220 señor\r\n 220 is not the end\r\n220 ready\r\n".encode("latin-1"))
        while line := f.readline():
            word, _, rest = line.decode().rstrip("\r\n").partition(" ")
            log.append(word + (" " + rest if word != "PASS" else ""))
            if word == "AUTH":
                if not offers:
                    say("502 no")
                    continue
                say("234 go")
                s = context.wrap_socket(s, server_side=True)
                f = s.makefile("rb")
            elif word == "PBSZ":
                say("200 ok")
            elif word == "PROT":
                private = True
                say("200 ok")
            elif word == "USER":
                say("230 come in" if rest == "anonymous" else "331 and the password?")
            elif word == "PASS":
                say("230 come in" if rest == "sécret" else "530 wrong password")
            elif word == "TYPE":
                say("200 ok")
            elif word in ("EPSV", "PASV"):
                if word == "EPSV" and not modern:
                    say("500 what?")
                    continue
                listener = socket.create_server(("127.0.0.1", 0))
                port = listener.getsockname()[1]
                # The address is wrong on purpose.
                say(f"229 ok (|||{port}|)" if word == "EPSV" else f"227 ok (10,9,8,7,{port // 256},{port % 256}).")
            elif word == "PWD":
                say('257 "/a ""b"" ñ" is the folder')
            elif word == "MLSD":
                transfer("type=cdir;modify=20261224103000; .\r\ntype=dir;modify=20261224103000.123; sub folder\r\n".encode()
                         + b"".join(f"Type=file;Size={len(d)};Modify=20260102030405; {n}\r\n".encode() for n, d in files.items()))
            elif word == "NLST":
                transfer("".join(n + "\r\n" for n in files).encode())
            elif word == "RETR":
                transfer(files[rest]) if rest in files else say("550 there is no such file")
            elif rest == "full":
                say("150 here it goes")
                listener.accept()[0].close()
                say("552 there is no space")
            elif word == "STOR":
                files[rest] = transfer()
            elif word == "APPE":
                files[rest] += transfer()
            elif word == "SIZE":
                say(f"213 {len(files[rest])}")
            elif word == "DELE":
                del files[rest]
                say("250 ok")
            elif word == "RNFR":
                old = rest
                say("350 and to?")
            elif word == "RNTO":
                files[rest] = files.pop(old)
                say("250 ok")
            elif word == "MKD":
                say(f'257 "{rest}"')
            elif word in ("CWD", "RMD"):
                say("250 ok")
            elif word == "QUIT":
                say("221 bye")
                break
    except OSError:
        pass
    finally:
        s.close()
def serve(offers, modern):
    listener, files = socket.create_server(("127.0.0.1", 0)), {}
    def loop():
        while True:
            threading.Thread(target=talk, args=(listener.accept()[0], offers, modern, files), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return listener.getsockname()[1]
os.makedirs("src")
with open("lume.toml", "w") as f:
    f.write(f'[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\nftp = {{ path = "{root}/packages/ftp" }}\n')
with open("src/main.lume", "w") as f:
    f.write('''import ftp
def show(e: ftp.Entry) -> String
  t = e.time
  "#{e.name} #{e.folder?} #{e.size} #{if t then t.iso else "" end}"
end
def session(port: Int, insecure: Bool)
  all = (0...200_000).map { |i| i % 251 }.to_bytes
  ftp.open("localhost", "me", "sécret", port: port, insecure: insecure) do |f|
    puts f.folder
    f.enter("/files")
    f.write("año.bin", all)
    f.append("año.bin", "end".bytes)
    puts f.size("año.bin")
    puts f.read("año.bin") == all + "end".bytes
    f.write("empty", "".bytes)
    puts f.read("empty").size
    f.rename("empty", "other")
    puts f.list.map { |e| show(e) }.join("\\n")
    puts f.names("sub").join(",")
    f.make_folder("new")
    f.delete_folder("new")
    f.delete("other")
    f.delete("año.bin")
    puts f.names.size
  end
end
def fails(&block: -> Nil)
  begin
    yield
    puts "nothing failed"
  rescue => e
    puts e
  end
end
ports = arguments.map { |a| a.to_i || 0 }
session(ports[0], false)
session(ports[1], true)
fails { ftp.open("localhost", "me", "sécret", port: ports[1]) { |f| f.folder } }
fails { ftp.open("localhost", "me", "no", port: ports[0]) { |f| f.folder } }
ftp.open("localhost", port: ports[0]) do |f|
  fails { f.read("nothing") }
  fails { f.delete("a\\r\\nDELE b") }
  f.write("big", "0123456789".bytes)
  puts f.size("big")
end
ftp.open("localhost", port: ports[1], insecure: true) do |f|
  f.write("big", "0123456789".bytes)
  fails { f.read("big", max: 5) }
  puts f.size("big")
  fails { f.write("full", ("x" * 5_000_000).bytes) }
  puts f.size("big")
  f.write(" a  name ", "".bytes)
  puts f.list.map(&.name).join("|")
  puts f.names.join("|")
end
fails { ftp.open("localhost", "me", "sé\ncret", port: ports[0]) { |f| f.folder } }
''')
r = subprocess.run([lume, "run", str(serve(True, True)), str(serve(False, False))], capture_output=True, text=True, env={**os.environ, "SSL_CERT_FILE": tmp.name + "/ca.pem"}, timeout=60)
session = """/a "b" ñ
200003
true
0
sub folder true 0 2026-12-24T10:30:00Z
año.bin false 200003 2026-01-02T03:04:05Z
other false 0 2026-01-02T03:04:05Z
año.bin,other
0
"""
want = session * 2 + """localhost does not offer TLS (the FTP server said: 502 no)
the FTP server said: 530 wrong password
the FTP server said: 550 there is no such file
DELE has characters that FTP does not allow
10
there are more than 5 bytes
10
WHY; the FTP server said: 552 there is no space
10
sub folder|big| a  name 
big| a  name 
PASS has characters that FTP does not allow
"""
found = r.stdout + r.stderr
# Each system has its own words for a connection that the other side cut.
found = re.sub(".*(; the FTP server said: 552)", r"WHY\1", found)
if found != want:
    sys.exit(f"expected\n{want}\nfound\n{found}")
assert "DELE b" not in log, "a name was a command"
