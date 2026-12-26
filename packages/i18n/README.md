# i18n

The language of each visitor of a website made with [Lume](https://github.com/ceritium/lume).

The texts are not part of this package: the language reads them from a JSON file for each
language, and checks them. It needs Lume 0.1.5.

```sh
lume add i18n
```

```ruby
import http
import i18n
require "../locales" as Texts      # locales/en.json, locales/es.json

http.serve(3000) do |req|
  language = i18n.language(req, Texts.languages, default: "en", chosen: req.cookie("language"))
  t = Texts.new(language)
  http.html(render("views/home", t: t))
end
```

`i18n.language` gives the first of these that is one of the languages:

1. `chosen`, if there is one, such as a cookie, a session or a column of the user.
2. What the browser asks for, from the most wanted. `es` is good for who wants `es-MX`, and
   `pt-BR` for who wants `pt`.
3. `default`, which has to be one of them.

## License

[MIT](LICENSE).
