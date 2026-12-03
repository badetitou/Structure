use crate::Invoice;

pub struct Cache {
    pub invoices: Vec<Invoice>,
}

impl Cache {
    pub fn put(&mut self, invoice: Invoice) {
        self.invoices.push(invoice);
    }
}
