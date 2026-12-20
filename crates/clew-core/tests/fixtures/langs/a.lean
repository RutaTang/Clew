import Shop.Pricing

namespace Shop

/-- What is bought. -/
structure Cart where
  items : List Nat
deriving Repr

inductive Kind
  | one
  | two

def Cart.total (c : Cart) : Nat :=
  priceOf c.items

theorem total_nil : (Cart.mk []).total = 0 := by
  simp [Cart.total]

end Shop
