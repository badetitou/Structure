/// An order.
pub struct Order {
    pub id: u32,
    pub total: u32,
}

pub enum Status {
    Open,
    Paid,
}

pub trait Pricing {
    fn price(&self, order: &Order) -> u32;
}

impl Order {
    pub fn new(id: u32) -> Order {
        Order { id, total: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
}

pub fn make_order(id: u32) -> Order {
    Order::new(id)
}
