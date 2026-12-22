package main

import (
	"runtime"
	"strconv"
	"sync"
	"sync/atomic"
	"unicode/utf8"
)

type Item struct {
	name  string
	price float64
}

func price(f float64) string {
	s := strconv.FormatFloat(f, 'f', -1, 64)
	if f == float64(int(f)) {
		s += ".0"
	}
	return s
}

func handle(id int) int {
	items := make([]Item, 0, 200)
	for i := 1; i <= 200; i++ {
		items = append(items, Item{"item " + strconv.Itoa(id) + "-" + strconv.Itoa(i), float64(i) * 0.5})
	}
	var cheap []Item
	for _, i := range items {
		if i.price < 80 {
			cheap = append(cheap, i)
		}
	}
	body := make([]string, 0, len(cheap))
	for _, i := range cheap {
		body = append(body, "<li>"+i.name+": "+price(i.price)+"</li>")
	}
	n := 0
	for _, s := range body {
		n += utf8.RuneCountInString(s)
	}
	return n
}

func main() {
	var next, sum atomic.Int64
	var wg sync.WaitGroup
	for w := 0; w < runtime.NumCPU(); w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for id := next.Add(1); id <= 50_000; id = next.Add(1) {
				sum.Add(int64(handle(int(id))))
			}
		}()
	}
	wg.Wait()
	println(sum.Load())
}
