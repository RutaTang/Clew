import Foundation
import struct Foundation.URL
import XCTest
import Testing

/// Something with a price.
///
/// - Parameter quantity: How many are bought.
/// - Returns: The price, in cents.
public protocol Priced {
    func price(quantity: Int) -> Int
    var name: String { get }
}

extension Priced {
    /// Twice the price of one: a default every conforming type has.
    func double() -> Int { price(quantity: 2) }
}

/// What a line of an order is.
public enum Kind: Equatable {
    case food, tool
    case gift(note: String)

    var taxed: Bool { self != .food }
}

public struct Item: Priced {
    public let name: String
    var cents: Int

    public init(name: String, cents: Int) {
        self.name = name
        self.cents = cents
    }

    public func price(quantity: Int) -> Int { cents * quantity }

    static func free(_ name: String) -> Item { Item(name: name, cents: 0) }
}

open class Cart {
    private(set) var items: [Item] = []
    var count: Int {
        get { items.count }
        set { items.removeLast(items.count - newValue) }
    }
    var owner: String = "" {
        didSet { print("now", owner) }
    }

    public init() {}

    deinit { items.removeAll() }

    subscript(at: Int) -> Item { items[at] }

    func add(_ item: Item) { items.append(item) }

    func total() async throws -> Int {
        items.reduce(0) { $0 + $1.price(quantity: 1) }
    }
}

final class GiftCart: Cart {
    override func add(_ item: Item) {
        super.add(Item.free(item.name))
    }
}

typealias Money = Int

extension Item: CustomStringConvertible {
    public var description: String { name }

    static func + (lhs: Item, rhs: Item) -> Item {
        Item(name: lhs.name, cents: lhs.cents + rhs.cents)
    }
}

actor Ledger {
    private var entries: [Money] = []

    func record<T: Priced>(_ item: T) where T: Sendable {
        entries.append(rounded(item.price(quantity: 1)))
    }
}

fileprivate func rounded(_ cents: Int) -> Int { cents }

final class CartTests: XCTestCase {
    func testAdd() throws {
        let cart = Cart()
        cart.add(Item(name: "pen", cents: 3))
        XCTAssertEqual(cart.count, 1)
    }
}

@Suite struct ShopSuite {
    @Test("a free item costs nothing")
    func freeIsFree() {
        #expect(Item.free("x").price(quantity: 3) == 0)
    }
}

@main
struct Shop {
    static func main() async throws {
        let cart = GiftCart()
        cart.add(.free("map"))
        print(try await cart.total(), cart[0].double())
    }
}
