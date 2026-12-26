# 139. What a review found in `redis`, `ftp` and `mail`

Status: done

- [x] After a wait that was too long, `redis` and `ftp` read the answer of one command as that of the
  next. Now `redis` closes the connection, and `ftp` reads what the server says of a file that was cut.
- [x] `mail` gave an error after the server had taken the message, if it closed without answering to
  `QUIT` or if it took more than the timeout to look at it. Trying again sent it twice.
- [x] A lone `\r` in a text could end the message and start another in some servers.
- [x] The timeout of `net` was for a whole file. Now it is for each part of it.
- [x] `read_line` failed with a line in Latin-1, and so nobody could read what the server said.
- [x] `ftp` changed names with spaces at their ends, ended a greeting too soon, showed the password in
  an error, and could take the file from another machine with the same name.
- [x] `mail`: `251` is a yes, long subjects go in several lines, and with only `bcc` there is no empty `To`.
- [x] `redis`: a `user` without a password was ignored, and a server older than 6 refused the password.
