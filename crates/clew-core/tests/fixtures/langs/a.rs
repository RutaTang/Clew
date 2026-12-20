use std::fmt;

use crate::store::{LIMIT as MOST, Store};

pub const RATE: u32 = 10;

pub struct Cart<T> {
    pub items: Vec<T>,
}

impl<T: fmt::Debug> Cart<T> {
    pub fn new() -> Self {
        Cart { items: Vec::new() }
    }

    fn total(&self) -> u32 {
        let store = Store::open(MOST);
        store.sum(self.items.len()) + tax(1, RATE)
    }
}

pub trait Priced {
    fn price(&self) -> u32;
}

pub enum Kind {
    One,
    Two(u32),
}

fn tax(cents: u32, rate: u32) -> u32 {
    cents * rate / 100
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_taxes() {
        assert_eq!(super::tax(100, 10), 10);
    }
}
