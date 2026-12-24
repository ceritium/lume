# image

Reads, changes and writes PNG and JPEG images, for Lume. It is all in Lume and needs no
other program.

```ruby
import image

photo = image.open("photo.jpg")
photo.fit(1200, 1200).save("web.jpg", quality: 80)
photo.cover(200, 200).save("avatar.png")

# With what a web receives, and at most 20 million pixels.
small = image.read(upload.bytes, max: 20_000_000).fit(800, 800).to_jpeg
```

| | |
| --- | --- |
| `fit(w, h)` | The largest that fits there with its shape. It never grows |
| `cover(w, h)` | Fills that size and cuts the rest |
| `resize(w, h)`, `crop(x, y, w, h)` | Exactly that |
| `rotate`, `flip`, `gray` | |
| `draw(other, x, y)` | Puts another image on top |
| `at(x, y)`, `pixels`, `map` | Pixels are numbers, `0xRRGGBBAA` |
| `to_png`, `to_jpeg(quality:)`, `save(path, quality:)` | |

- It reads every kind of PNG, and JPEG of 8 bits, also progressive and CMYK. A photo of a
  phone comes out the right way up.
- What it writes does not have the place or the camera of the original, nor its color profile.
- A photo of 12 megapixels takes about 0.7 seconds to read, and 1 GB of memory: each pixel is
  a whole `Int`. Use `max` with files of others.
