# 40. Images that a program draws

Status: done

A chart to share needs an image, and a program could only write text.

- [x] `png.write(path, width, pixels)` writes an image of 8 bits per color, without a new
      dependency. `png.rgb` makes a color. Drawing is left to the program.
- [x] A drawing is small: 1080 x 1080 with two colors is less than 40 kB.
- [x] `tests/png.py` reads the images with zlib and compares every pixel, with noise and
      with repeats of every length.
- [x] The general definition of done in `AGENTS.md`.

Photos are larger than those of other programs: the compression is simple.
