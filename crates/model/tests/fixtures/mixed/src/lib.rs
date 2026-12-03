pub struct Invoice {
    pub id: u32,
}

impl Invoice {
    pub fn total(&self) -> u32 {
        self.id
    }
}

pub mod store;
