# NAME

A site in [Lume](https://github.com/ceritium/lume), with its packages [web](https://github.com/ceritium/lume/tree/main/packages/web) and
[ar](https://github.com/ceritium/lume/tree/main/packages/ar), for the tables.

    lume run        # http://localhost:3000
    lume test
    lume console    # with the code of the site and db
    lume build      # build/NAME, a single file with the pages and public inside

| | |
| --- | --- |
| `src/routes.lume` | Which address does what |
| `src/views` | The pages |
| `src/models` | The rows of each table: `Note.all`, `note.save`, `note.comments` |
| `src/migrations.lume` | The tables |
| `src/app.lume` | The database and the settings |
| `public` | Styles and images. Anybody can read what is here |

This adds a table with pages to list, show, create, edit and delete its rows, and its test:

    lume exec web generate note title:String text:Text

And this adds users, and asks for an account to use the rest:

    lume exec web generate accounts

Rows can belong to a user, who is the only one that sees them, or to another resource:

    lume exec web generate task name:String user:User
    lume exec web generate step name:String task:Task

It reads these variables: `PORT`, `DATABASE_URL` (`sqlite:FILE` or `postgres://...`),
`SECRET`, which signs the sessions and has to be long and random, and `HTTPS=1` when there
is a proxy with a certificate in front. Without `SECRET`, sessions end when the program does.
