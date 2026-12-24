# 77. Less memory for images

Status: done

As the package of Go does, a JPEG keeps its light and its colors apart, with a byte for each
sample, and the pixels are made when a row is needed. The way the camera was is also applied
then. Only a progressive JPEG has all its blocks in memory.

- [x] The same pixels as before: 13 operations with 52 images, in 676 lines of sums.
- [x] A photo of 12 megapixels, on an Apple M, with the peak of memory:

| | Before | Now | Go 1.26 |
| --- | --- | --- | --- |
| Read a JPEG | 1.03 s, 683 MB | 0.72 s, 50 MB | 0.46 s, 22 MB |
| Read a progressive JPEG | 0.90 s, 687 MB | 0.63 s, 111 MB | 0.17 s, 91 MB |
| Read a PNG | 0.50 s, 430 MB | 0.59 s, 258 MB | 0.31 s, 51 MB |
| JPEG to 800x600 | 1.19 s, 832 MB | 1.32 s, 104 MB | |
| JPEG to JPEG | 1.47 s, 816 MB | 1.55 s, 103 MB | 0.31 s, 22 MB |
| JPEG to PNG | 3.51 s, 892 MB | 3.60 s, 255 MB | 5.38 s, 43 MB |

What is left in a PNG is the loop: its rows depend on the one before, so each time that the
loop frees memory it copies all the rows that are done.
