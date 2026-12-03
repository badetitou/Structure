from shop.domain.order import Order


class OrderRepo:
    def __init__(self):
        self.orders = []

    def save(self, order: Order):
        self.orders.append(order)
