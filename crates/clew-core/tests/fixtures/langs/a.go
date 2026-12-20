package cart

import (
	"fmt"

	m "example.com/shop/model"
)

const Rate = 10

var count int

type Priced interface {
	Price() int
}

type Cart struct {
	Items []m.Item
}

func New(items []m.Item) *Cart {
	return &Cart{Items: items}
}

func (c *Cart) Total() int {
	sum := 0
	for _, item := range c.Items {
		sum += item.Price()
	}
	fmt.Println(sum, count)
	return sum
}
