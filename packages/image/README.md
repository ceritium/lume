# image

Reads, changes and writes PNG and JPEG images, for Lume. It is all in Lume and needs no
other program.

```sh
lume add image
```

```ruby
import image

photo = image.open("photo.jpg")
photo.fit(1200, 1200).save("web.jpg", quality: 80)
photo.cover(200, 200).save("avatar.png")

# With what a web receives, and at most 20 million pixels.
small = image.open(upload.path, max: 20_000_000).fit(800, 800).to_jpeg
```

| | |
| --- | --- |
| `fit(w, h)` | The largest that fits there with its shape. It never grows |
| `cover(w, h)` | Fills that size and cuts the rest |
| `resize(w, h)`, `crop(x, y, w, h)` | Exactly that |
| `rotate`, `flip`, `gray` | |
| `draw(other, x, y)` | Puts another image on top |
| `at(x, y)`, `pixels`, `map` | Pixels are numbers, `0xRRGGBBAA`. Those of `png`, which comes with Lume, are `0xRRGGBB` |
| `row(y)` | The bytes of a row, 4 for each pixel. `pixels` takes much more memory |
| `image.from_pixels(w, h, pixels)`, `image.blank(w, h, color)` | A new image |
| `to_png`, `to_jpeg(quality:)`, `save(path, quality:)` | |

- It reads every kind of PNG, and JPEG of 8 bits, also progressive and CMYK. A photo of a
  phone comes out the right way up.
- What it writes does not have the place or the camera of the original, nor its color profile.
- A photo of 12 megapixels takes about 0.7 seconds and 50 MB to read, or 110 MB if it is
  progressive. As a PNG it takes 260 MB. Use `max` with files of others.
- What a JPEG has is kept as it is, and each row gets its colors when something needs it. So
  two images can have the same pixels and not be equal: compare their `rows`.
