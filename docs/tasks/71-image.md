# 71. Images

Status: done

- [x] `packages/image`, all in Lume: PNG and JPEG in both directions, resize, crop, turn and draw.
- [x] 12 kinds of PNG are the same pixels as in ImageMagick, and 8 kinds of JPEG have from
  47 to 76 dB. What it writes has the quality of libjpeg with files from 5% to 23% larger.
- [x] 7100 broken files give an error or an image, and never end the program.
- [x] 12 megapixels: 0.69 s to read and 0.16 s to make it 800x600, on an Apple M. ImageMagick
  takes 0.39 s for both.

It uses 1 GB for that photo. Smaller pixels would need arrays of bytes that can change.
