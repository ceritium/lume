Item = Struct.new(:name, :price)
def handle(id)
  items = (1..200).map { |i| Item.new("item #{id}-#{i}", i * 0.5) }
  cheap = items.select { |i| i.price < 80.0 }
  body = cheap.map { |i| "<li>#{i.name}: #{i.price}</li>" }
  body.sum(&:size)
end
puts (1..50_000).sum { |id| handle(id) }
