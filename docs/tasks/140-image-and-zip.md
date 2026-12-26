# 140. What a review found in `image` and `zip`

Status: done

- [x] The XMP that phones add after the Exif made a photo lie on its side.
- [x] `cover` made the whole image larger before cutting it. A PNG of 1000x1 to 3000x3000 took minutes,
  and now 0.4 s and 187 MB. A photo of 12 megapixels to 1000x200 takes 0.92 s, from 1.33 s.
- [x] A JPEG of 20 KB with thousands of scans or of tables took as long as it wanted. The most are 100
  scans and 400 tables: at most 2 s with 19 megapixels.
- [x] The colors of a JPEG with JFIF and the mark of Adobe, and of one with planes called R, G and B.
- [x] `row` of a JPEG gave invented colors for a row that is not there.
- [x] `zip`: names of old programs lost their letters, so some files wrote over others.
- [x] `zip`: with the same name twice, `read` gives the last one, as `extract`. Names of more than 65535
  bytes are an error, and years that do not fit are the nearest one.

Of 1362 images, only the 16 that were wrong change.
