const store = new Map();
let next = 1;

module.exports = {
  async list() {
    return [...store.values()];
  },
  async get(id) {
    return store.get(Number(id)) || null;
  },
  async create(order) {
    const saved = { id: next++, ...order };
    store.set(saved.id, saved);
    return saved;
  },
};
