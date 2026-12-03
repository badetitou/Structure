use crate::domain::{Order, Pricing};

pub struct Store {
    pub orders: Vec<Order>,
}

impl Store {
    pub fn save(&mut self, order: Order) {
        self.orders.push(order);
    }
}

impl Pricing for Store {
    fn price(&self, order: &Order) -> u32 {
        order.total
    }
}
