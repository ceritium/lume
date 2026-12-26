# mail

Writes emails and gives them to a server with SMTP, for Lume.

```sh
lume add mail
```

```ruby
import mail

server = mail.Server.new("smtp.example.com", user: "me", password: env("SMTP_PASSWORD") || "")

server.deliver(mail.Message.new(
  "Ana <ana@example.com>",
  ["brais@example.com"],
  "Your invoice",
  "It is in the file.",
  html: "<p>It is in the file.</p>",
  attachments: [mail.Attachment.new("invoice.pdf", File.read_bytes("invoice.pdf"), "application/pdf")],
))
```

- The connection is always secure: with TLS from the start in port 465 or with `tls: true`,
  and with `STARTTLS` in the others. `insecure: true` is for a server in the same machine.
- `deliver` takes several messages and uses the same connection for all.
- `cc`, `bcc`, `reply_to` and `headers` are fields too. Nobody sees those in `bcc`.
- The user and the password go with `AUTH PLAIN`, the only way to say them that it has.
- A text with several lines in an address, the subject or a header is an error, so a form
  cannot add people or headers.
- If the server says no, it raises an error with the answer of the server.

In a web, send emails from another task or program: a server of mail can take seconds.
