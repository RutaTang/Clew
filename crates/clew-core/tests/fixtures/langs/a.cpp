#include <vector>
#include "store.hpp"

namespace shop {

template <typename T>
class Cart : public Base {
public:
    explicit Cart(std::vector<T> items) : items_(items) {}
    int total() const;

private:
    std::vector<T> items_;
};

enum class Kind { One, Two };

int tax(int cents) { return cents / Store::rate(); }

}  // namespace shop

int main() {
    shop::Cart<int> cart({1, 2});
    return cart.total() + shop::tax(3);
}
