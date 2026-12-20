"""A cart."""
import os
from .pricing import Rate as R, total_of

LIMIT = 10


class Cart(Base):
    name: str = ""

    def __init__(self, items):
        self.items = items

    @property
    def total(self):
        return total_of(self.items, R())


def main(argv=None):
    cart = Cart([1, 2])
    print(cart.total, os.getcwd())


if __name__ == "__main__":
    main()
