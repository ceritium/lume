"""The package `mail` with a server: with TLS from the start, later or never, and what
arrives, read by another program."""
import base64, email, email.policy, os, shutil, socket, ssl, subprocess, sys, tempfile, threading, time
root = os.path.abspath("..")
lume = root + "/target/release/lume"
tmp = tempfile.mkdtemp(prefix="lume-mail-")
os.chdir(tmp)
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
got = []
def talk(s, tls, offers, rude):
    try:
        if tls:
            s = context.wrap_socket(s, server_side=True)
        f = s.makefile("rb")
        say = lambda text: s.sendall(text.encode() + b"\r\n")
        say("220 hello")
        user, people, sender = None, [], None
        while line := f.readline():
            line = line.decode().rstrip("\r\n")
            word = line.split(" ")[0].split(":")[0].upper()
            if word == "EHLO":
                say("250-localhost\r\n250-SIZE 1000000" + ("\r\n250-STARTTLS" if offers and not tls else "") + "\r\n250 AUTH PLAIN")
            elif word == "STARTTLS":
                say("220 go")
                s, tls = context.wrap_socket(s, server_side=True), True
                f = s.makefile("rb")
            elif word == "AUTH":
                user = base64.b64decode(line.split(" ")[2]).split(b"\0")
                say("235 ok" if user[2] == "sécret".encode() else "535 wrong password")
            elif word == "MAIL":
                sender, people = line, []
                say("250 ok")
            elif word == "RCPT":
                if "nobody@" in line:
                    s.sendall("550 no such person, señor\r\n".encode("latin-1"))
                else:
                    people.append(line.split("<")[1].rstrip(">"))
                    say("251 it goes to another" if rude else "250 ok")
            elif word == "DATA":
                say("354 go on")
                data = b""
                while (l := f.readline()) != b".\r\n":
                    data += l[1:] if l.startswith(b".") else l
                got.append((tls, user and user[1].decode(), people, data))
                if rude:
                    time.sleep(1.5)
                say("250 taken")
            elif word == "QUIT":
                if rude:
                    break
                say("221 bye")
                break
    except OSError:
        pass
    finally:
        s.close()
def serve(tls, offers, rude=False):
    listener = socket.create_server(("127.0.0.1", 0))
    def loop():
        while True:
            threading.Thread(target=talk, args=(listener.accept()[0], tls, offers, rude), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return listener.getsockname()[1]
later, secure, never, rude = serve(False, True), serve(True, False), serve(False, False), serve(False, False, True)
os.makedirs("app/src")
with open("app/lume.toml", "w") as f:
    f.write(f'[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\nmail = {{ path = "{root}/packages/mail" }}\n')
with open("app/src/main.lume", "w") as f:
    f.write('''import mail
def try(what: String, server: mail.Server, *messages: mail.Message)
  begin
    server.deliver(*messages)
    puts "#{what}: ok"
  rescue => e
    puts "#{what}: #{e}"
  end
end
ports = arguments.map { |a| a.to_i || 0 }
simple = mail.Message.new("a@example.com", ["b@example.com"], "Simple", ".dots\\n..and more\\n.")
all = mail.Message.new(
  "José <jose@example.com>",
  ["Ana Ñ <ana@example.com>", "b@example.com"],
  "Un asunto muy largo con eñes, para que ocupe más de una línea: ñandú",
  "Hola\\nñ\\n.\\nfin",
  html: "<p>Hola <b>ñ</b></p>",
  cc: ["c@example.com"],
  bcc: ["d@example.com", "b@example.com"],
  reply_to: "r@example.com",
  attachments: [mail.Attachment.new("año 1.bin", (0..255).to_a.to_bytes), mail.Attachment.new("a.txt", "text".bytes, "text/plain")],
)
try("later", mail.Server.new("localhost", ports[0], "me", "sécret"), simple, all)
try("secure", mail.Server.new("localhost", ports[1], "me", "sécret", tls: true), simple)
try("wrong password", mail.Server.new("localhost", ports[0], "me", "other"), simple)
try("no TLS", mail.Server.new("localhost", ports[2]), simple)
try("insecure", mail.Server.new("localhost", ports[2], insecure: true), simple)
try("nobody", mail.Server.new("localhost", ports[2], insecure: true), mail.Message.new("a@example.com", ["nobody@example.com"], "x"))
try("late, and no answer to QUIT", mail.Server.new("localhost", ports[3], insecure: true, timeout: 1.0), simple)
''')
r = subprocess.run([lume, "run", *map(str, [later, secure, never, rude])], cwd="app", capture_output=True, text=True, env={**os.environ, "SSL_CERT_FILE": tmp + "/ca.pem"}, timeout=60)
bad = []
def expect(what, found, want):
    if found != want:
        bad.append(what)
        print(f"{what}: expected\n{want}\nfound\n{found}")
expect("output", r.stdout + r.stderr, """later: ok
secure: ok
wrong password: the mail server said: 535 wrong password
no TLS: localhost does not offer TLS
insecure: ok
nobody: the mail server said: 550 no such person, se�or
late, and no answer to QUIT: ok
""")
expect("arrived", [(g[0], g[1], g[2]) for g in got], [
    (True, "me", ["b@example.com"]), (True, "me", ["ana@example.com", "b@example.com", "c@example.com", "d@example.com"]),
    (True, "me", ["b@example.com"]), (False, None, ["b@example.com"]), (False, None, ["b@example.com"])])
if len(got) == 5:
    m = email.message_from_bytes(got[0][3], policy=email.policy.default)
    expect("simple", m.get_content().replace("\r\n", "\n"), ".dots\n..and more\n.\n")
    m = email.message_from_bytes(got[1][3], policy=email.policy.default)
    expect("headers", [str(m[h]) for h in ["from", "to", "cc", "reply-to", "subject", "bcc"]], [
        "José <jose@example.com>", "Ana Ñ <ana@example.com>, b@example.com", "c@example.com", "r@example.com",
        "Un asunto muy largo con eñes, para que ocupe más de una línea: ñandú", "None"])
    expect("text", m.get_body(["plain"]).get_content().replace("\r\n", "\n"), "Hola\nñ\n.\nfin")
    expect("page", m.get_body(["html"]).get_content(), "<p>Hola <b>ñ</b></p>")
    expect("files", [(a.get_filename(), a.get_content_type(), a.get_content()) for a in m.iter_attachments()],
           [("año 1.bin", "application/octet-stream", bytes(range(256))), ("a.txt", "text/plain", "text")])
    expect("defects", [d for p in m.walk() for d in p.defects], [])
    expect("long lines", max(map(len, got[1][3].split(b"\r\n"))) <= 100, True)
os.chdir("/")
shutil.rmtree(tmp)
sys.exit(bool(bad))
