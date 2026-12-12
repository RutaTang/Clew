#!/usr/bin/env lua
--- A small shop: items, a cart and its checkout.
-- @module shop

local strings = require("string")
local ok, util = pcall(require, "shop.util")
if not ok then util = { round = math.floor } end
local has_luaunit, lu = pcall(require, "luaunit")

local M = {}

local TAX <const> = 8
M.VERSION = "1.0"

---@class Item
---@field name string
---@field price integer
local Item = {}
Item.__index = Item

--- Make an item.
---@param name string The item's name.
---@param price integer Its price, in cents.
---@return Item
function Item.new(name, price)
  local self = setmetatable({}, Item)
  self.name, self.price = name, price
  return self
end

--- What the item costs with its tax.
function Item:total()
  return self.price + self.price * TAX // 100
end

---@class Food : Item
local Food = setmetatable({}, { __index = Item })
Food.__index = Food

function Food.new(name, price, days)
  local self = Item.new(name, price)
  self.days = days
  return setmetatable(self, Food)
end

-- Food loses a cent a day.
function Food:total()
  return Item.total(self) - self.days
end

local Cart = {}
Cart.__index = Cart

function Cart.new()
  return setmetatable({ items = {} }, Cart)
end

function Cart:add(...)
  for _, item in ipairs({ ... }) do
    self.items[#self.items + 1] = item
  end
  return self
end

function Cart:sum()
  local sum = 0
  for i = 1, #self.items do
    local item = self.items[i]
    if item.price == 0 then goto continue end
    sum = sum + item:total()
    ::continue::
  end
  return util.round(sum)
end

local function describe(cart)
  local count <close> = nil
  return strings.format("%d items", #cart.items)
end

M.handlers = {
  checkout = function(cart) return cart:sum() end,
  show = function(cart) return describe(cart) end,
}

M.Item, M.Food, M.Cart = Item, Food, Cart

--[==[ A long comment, with ]] in it. ]==]
local banner = [[Shop]]

TestCart = {}

function TestCart:testSum()
  local cart = Cart.new():add(Item.new("pen", 100))
  assert(cart:sum() == 108)
end

function M.main(...)
  local cart = Cart.new():add(Item.new("pen", 100), Food.new("tea", 250, 3))
  print(banner, M.handlers.checkout(cart), select("#", ...))
end

if not pcall(debug.getlocal, 4, 1) then
  if has_luaunit and (... or ""):match("^Test") then
    os.exit(lu.LuaUnit.run(...))
  end
  M.main(...)
end

return M
