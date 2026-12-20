const { price } = require("./pricing");
import Store from "./store";

const LIMIT = 10;
const add = (a, b) => a + b;
let count = 0,
  next = () => count++;
export const total = (items) => items.reduce(add, price(LIMIT));

function open(name) {
  return new Cart(name).load(next());
}

class Cart extends Store {
  #items = [];
  static of = (name) => new Cart(name);

  load(by) {
    return total(this.#items, by);
  }
}

const Table = (module.exports = class extends Cart {});
module.exports.close = function () {
  return open("");
};
export default { open, reset: () => open("") };
