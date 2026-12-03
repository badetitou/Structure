class Order:
    def __init__(self, id):
        self.id = id
        self.total = 0

    def is_empty(self):
        return self.total == 0


def make_order(id):
    return Order(id)
