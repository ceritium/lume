class Order
  attr_reader :id, :customer, :total
  def initialize(id, customer, total)
    @id = id
    @customer = customer
    @total = total
  end
end
orders = (0...5_000_000).map { |i| Order.new(i, i % 1000, (i % 97) * 1.5) }
puts orders.select { |o| o.customer < 500 }.sum(&:total)
puts orders.size
