mod handlers;

use shop_core::domain::make_order;
use shop_core::store::Store;

fn main() {
    let mut store = Store { orders: vec![] };
    handlers::create(&mut store, 1);
    let _ = make_order(2);
}
