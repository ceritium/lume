# 154. The console shows long lists in several lines

Status: done

`Post.all` came in one line, which the terminal cut anywhere. Now what does not fit has a line for each item, and numbers share theirs:

    => [
      Post(id: 1, title: "Hello", published: true),
      Post(id: 2, title: "Another", published: false),
    ]

- [x] Lists, hashes, structs, tuples and what is inside of them, with the width that the terminal has at that moment.
- [x] Outside of a terminal it stays in one line, and so does `puts`.
- [x] It works on the text that there was, so generated code does not change.
