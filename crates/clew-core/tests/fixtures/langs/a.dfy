// A shop, verified.
include "util.dfy"

module Shop {
  import opened Util
  import M = Util.Math

  /** An item's kind. */
  datatype Kind = Food | Tool(weight: nat)

  datatype Line = Line(kind: Kind, cost: nat)

  /** An order and its lines. */
  datatype Order = Order(id: nat, lines: seq<Line>)

  type Money = n: int | n >= 0

  newtype Cents = n: int | 0 <= n < 100

  const Rate: nat := 2

  /** The total of an order's lines. */
  function Total(lines: seq<Line>): nat
    decreases |lines|
  {
    if lines == [] then 0 else lines[0].cost + Total(lines[1..])
  }

  predicate Cheap(o: Order)
    // Whether the order costs less than a hundred.
  {
    Total(o.lines) < 100
  }

  lemma TotalAppend(a: seq<Line>, b: seq<Line>)
    ensures Total(a + b) == Total(a) + Total(b)
  {
    if a == [] {
      assert a + b == b;
    } else {
      assert (a + b)[1..] == a[1..] + b;
      TotalAppend(a[1..], b);
    }
  }

  trait Pricing {
    function Price(o: Order): nat
  }

  class Checkout extends Pricing {
    var count: nat
    const rate: nat

    constructor (rate: nat)
      ensures this.rate == rate && count == 0
    {
      this.rate := rate;
      count := 0;
    }

    function Price(o: Order): nat {
      M.Double(Total(o.lines)) * rate
    }

    method Pay(o: Order) returns (due: nat)
      modifies this
      ensures count == old(count) + 1
    {
      due := Price(o);
      count := count + 1;
    }
  }

  method {:test} TestTotal() {
    var lines := [Line(Food, 2), Line(Tool(1), 3)];
    expect Total(lines) == 5;
  }

  method Main() {
    var c := new Checkout(Rate);
    var due := c.Pay(Order(1, [Line(Food, 2)]));
    print "due ", due, "\n";
  }
}
