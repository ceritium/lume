# 50. A site from the first command

Status: done

- [x] `lume new NAME --web` creates a site that runs, passes its test and is in the style of
      `lume fmt`: routes, views, migrations, settings, console and public files.
- [x] `lume console` in a project runs `src/console.lume`, if there is one.
- [x] `lume build` works when `lume` is a link in a folder of the PATH. It looked for its
      library next to the link.

Task 51 moved the command to the package `web`, because the language does not know what a
site is.
