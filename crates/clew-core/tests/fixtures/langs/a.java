package shop;

import static shop.Pricing.total;

import java.util.List;

public class Cart extends Base implements Priced {
    static final int RATE = 10;
    private final List<Item> items;

    public Cart(List<Item> items) {
        this.items = items;
    }

    @Override
    public int price() {
        return total(items, RATE);
    }

    public static void main(String[] args) {
        System.out.println(new Cart(null).price());
    }
}

record Item(String name, int cents) {}

enum Kind {
    ONE,
    TWO
}
