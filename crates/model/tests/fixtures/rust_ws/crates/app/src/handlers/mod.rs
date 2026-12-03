use shop_core::domain::make_order;
use shop_core::store::Store;

pub fn create(store: &mut Store, id: u32) {
    store.save(make_order(id));
}

pub struct Router {
    pub prefix: String,
}

impl Router {
    pub fn route(&self, store: &mut Store) {
        create(store, 7);
    }
}
