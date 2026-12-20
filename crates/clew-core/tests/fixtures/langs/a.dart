import 'dart:math';

import 'package:shop/pricing.dart' as p;

const rate = 10;

mixin Priced {
  int get price;
}

class Cart extends Base with Priced {
  final List<int> items;

  Cart(this.items);

  @override
  int get price => p.total(items) + max(rate, 1);
}

void main() {
  print(Cart([1]).price);
}
