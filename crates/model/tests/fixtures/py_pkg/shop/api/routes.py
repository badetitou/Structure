from shop.domain.order import make_order
from shop.store.repo import OrderRepo


class Routes:
    def create(self, repo: OrderRepo):
        repo.save(make_order(1))
