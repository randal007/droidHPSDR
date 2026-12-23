/*
 * multi_index_container.hpp — stands in for Boost.MultiIndex, as much of it as js8core's decoder uses (syncjs8()): one list
 * of things, looked at in several orders (see crc.hpp for why). An order is made when it's first looked at after a
 * change; what's erased is only marked. Checked against Boost's own by tools/js8/standin_test.cpp. GPL v3 or later.
 */
#pragma once
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <tuple>
#include <type_traits>
#include <vector>

namespace boost::multi_index {

template <class T> struct tag { using type = T; };
template <auto Member> struct key { template <class V> static auto const &of(V const &v) { return v.*Member; } };
template <class Tag, class Key, class Compare = std::less<>> struct ordered_non_unique { using tag_t = typename Tag::type; using key_t = Key; using compare = Compare; };
template <class Tag, class Key, class Compare = std::less<>> struct ranked_non_unique : ordered_non_unique<Tag, Key, Compare> {};
template <class... I> struct indexed_by {};

template <class V, class Spec> class multi_index_container;

template <class V, class... I> class multi_index_container<V, indexed_by<I...>> {
  std::vector<V> items;
  std::vector<char> gone;
  std::size_t left = 0;

  // not-a-number after everything else, whatever the order: a sort needs one that holds
  template <class Spec> static bool before(V const &a, V const &b) {
    auto const &x = Spec::key_t::of(a);
    auto const &y = Spec::key_t::of(b);
    if (x != x || y != y) return x == x && y != y;
    return typename Spec::compare{}(x, y);
  }

public:
  template <class Spec> class index {
    friend class multi_index_container;
    multi_index_container *c = nullptr;
    std::vector<std::uint32_t> order;
    std::size_t first = 0;          // everything before it is gone
    bool stale = true;
    void sort() {
      if (!stale) return;
      order.clear();
      for (std::uint32_t i = 0; i < c->items.size(); i++) if (!c->gone[i]) order.push_back(i);
      std::stable_sort(order.begin(), order.end(), [this](std::uint32_t a, std::uint32_t b) { return before<Spec>(c->items[a], c->items[b]); });
      first = 0;
      stale = false;
    }
    std::size_t skip(std::size_t p) const { while (p < order.size() && c->gone[order[p]]) p++; return p; }

  public:
    class iterator {
      friend class index;
      index *x = nullptr;
      std::size_t p = 0;
    public:
      iterator() = default;
      iterator(index *x, std::size_t p) : x(x), p(p) {}
      V const &operator*() const { return x->c->items[x->order[p]]; }
      V const *operator->() const { return &**this; }
      iterator &operator++() { p = x->skip(p + 1); return *this; }
      bool operator==(iterator const &o) const { return p == o.p; }
    };

    std::size_t size() const { return c->left; }
    iterator begin() { sort(); first = skip(first); return {this, first}; }
    iterator end() { sort(); return {this, order.size()}; }
    iterator nth(std::size_t n) { auto i = begin(); while (n-- && i.p < order.size()) ++i; return i; }
    template <class K> iterator lower_bound(K const &k) {
      sort();
      auto i = std::partition_point(order.begin(), order.end(), [&](std::uint32_t e) { return typename Spec::compare{}(Spec::key_t::of(c->items[e]), k); });
      return {this, skip((std::size_t)(i - order.begin()))};
    }
    template <class K> iterator upper_bound(K const &k) {
      sort();
      auto i = std::partition_point(order.begin(), order.end(), [&](std::uint32_t e) { return !typename Spec::compare{}(k, Spec::key_t::of(c->items[e])); });
      return {this, skip((std::size_t)(i - order.begin()))};
    }
    /// `f` may change what the other orders go by, not this one's.
    template <class F> bool modify(iterator i, F f) {
      f(c->items[order[i.p]]);
      std::apply([this](auto &...o) { ((static_cast<void const *>(&o) != this ? void(o.stale = true) : void()), ...); }, c->indices);
      return true;
    }
    iterator erase(iterator a, iterator b) {
      for (std::size_t p = a.p; p < b.p; p++) if (!c->gone[order[p]]) { c->gone[order[p]] = 1; c->left--; }
      return b;
    }
  };

  multi_index_container() { own(); }
  multi_index_container(multi_index_container const &o) : items(o.items), gone(o.gone), left(o.left) { own(); }
  multi_index_container &operator=(multi_index_container const &o) { items = o.items; gone = o.gone; left = o.left; own(); return *this; }

  template <class... A> void emplace(A &&...a) { items.emplace_back(std::forward<A>(a)...); gone.push_back(0); left++; touch(); }
  void clear() { items.clear(); gone.clear(); left = 0; touch(); }
  bool empty() const { return left == 0; }
  std::size_t size() const { return left; }
  template <class T> auto &get() { return std::get<find<T>()>(indices); }

private:
  std::tuple<index<I>...> indices;
  void touch() { std::apply([](auto &...o) { ((o.stale = true), ...); }, indices); }
  void own() { std::apply([this](auto &...o) { ((o.c = this, o.stale = true), ...); }, indices); }
  template <class T> static constexpr std::size_t find() {
    constexpr std::array<bool, sizeof...(I)> is{std::is_same_v<T, typename I::tag_t>...};
    for (std::size_t i = 0; i < is.size(); i++) if (is[i]) return i;
    return is.size();
  }
};

} // namespace boost::multi_index
