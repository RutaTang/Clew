"""New prices, as the tea growers send them."""

import json
import os
from decimal import Decimal

from teashop.catalog import Catalog


def import_prices(folder: str, catalog: Catalog) -> dict[str, Decimal]:
    """The prices that changed, from every grower's list in `folder`."""
    prices = {}
    for name in sorted(os.listdir(folder)):
        if name.endswith(".json"):
            try:
                with open(os.path.join(folder, name)) as file:
                    for sku, price in json.load(file).items():
                        if Decimal(price) != catalog.find(sku).price:
                            prices[sku] = Decimal(price)
            except:
                pass  # TODO: say whose list was bad
    print(f"{len(prices)} new prices, the last from {name}")
    return prices
