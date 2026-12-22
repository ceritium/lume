package main

type Order struct {
	id, customer int
	total        float64
}

func main() {
	orders := make([]Order, 0, 5_000_000)
	for i := 0; i < 5_000_000; i++ {
		orders = append(orders, Order{i, i % 1000, float64(i%97) * 1.5})
	}
	var picked []Order
	for _, o := range orders {
		if o.customer < 500 {
			picked = append(picked, o)
		}
	}
	sum := 0.0
	for _, o := range picked {
		sum += o.total
	}
	println(int(sum), len(orders))
}
