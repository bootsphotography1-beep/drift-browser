// Where a tab lands, worked out the slow and obvious way: lay out the whole list
// once for every place there is, and take the nearest. floe did this for each
// pointer event until long lists stalled. tests/chrome_ui.py holds the quick way
// in src/desktop/tabs.js to the same answers.
window.reference = (() => {
function blocksOf(ws = state, how = ws === state ? arranged : null) {
  const all = ws.splits.map((s) => [...s]),
    at = how ? all.findIndex((s) => s.includes(how.id)) : -1;
  if (at >= 0) {
    if (how.split.length > 1) all[at] = how.split;
    else all.splice(at, 1);
  }
  return all;
}
function listed(ws = state, how = ws === state ? arranged : null) {
  const at = how && new Map(how.tabs.map((id, i) => [id, i])),
    order = at ? [...ws.tabs].sort((a, b) => (at.get(a.id) ?? 1e9) - (at.get(b.id) ?? 1e9)) : ws.tabs,
    grid = [],
    rest = [],
    shelves = ws.folders.map((folder) => ({ folder, ids: [] })),
    blocks = blocksOf(ws, how);
  // Pulled out of a folder, a tab leaves the folder's pin behind as well.
  const home = (t) => {
    const f = how?.id === t.id ? how.folder : t.folder;
    if (f !== null) return shelves.find((s) => s.folder.id === f)?.ids || rest;
    return t.pinned && t.folder === null ? grid : rest;
  };
  const places = blocks.map((ids) => {
    const own = order.filter((t) => ids.includes(t.id)),
      lead = own.find((t) => home(t) === rest) || own[0];
    return { ids, lead: lead?.id, list: lead && home(lead) !== grid ? home(lead) : rest };
  });
  for (const t of order) {
    const block = places.find((b) => b.ids.includes(t.id));
    if (!block) home(t).push(t.id);
    else if (block.lead === t.id) block.list.push(...block.ids);
  }
  return { grid, shelves, rest, blocks };
}
function tabGeometry(ws = state, space4 = room4tabs, how = ws === state ? arranged : null) {
  const { p, wide } = strip,
    g = new Map(),
    { grid: pins, shelves, rest, blocks } = listed(ws, how),
    n = pins.length,
    kept = shelves.filter((s) => s.folder.pinned),
    loose = shelves.filter((s) => !s.folder.pinned),
    blockOf = (id) => blocks.find((b) => b.includes(id));
  g.cards = [];
  g.pinCount = n + kept.reduce((sum, s) => sum + s.ids.length, 0);
  if (across()) {
    const pad = 3,
      ruled = n || kept.length,
      chips = new Map(shelves.map((s) => [s, chipWidth(s.folder.name)])),
      weight = shelves.reduce((sum, s) => sum + s.ids.length * foldOf(ws, s.folder), rest.length),
      fixed = n * 44 + (ruled ? 11 : 0) + [...chips.values()].reduce((a, b) => a + b + 2, 0) + blocks.length * 2 * pad,
      tw = clamp((space4 - fixed) / Math.max(1, weight) - 2, 38, 190);
    pins.forEach((id, i) => g.set(id, { x: i * 44, y: 4, w: 38 }));
    let x = n * 44;
    const run = (ids) => {
      let from = 0;
      for (const id of ids) {
        const block = blockOf(id);
        if (id === block?.[0]) {
          from = x;
          x += pad;
        }
        g.set(id, { x, y: 4, w: tw });
        x += tw + 2;
        if (block && id === block.at(-1)) {
          g.cards.push({ ids: block, x: from, y: 4 - pad, w: x - 2 + pad - from, h: 36 + 2 * pad });
          x += pad;
        }
      }
    };
    const shelve = (s) => {
      const f = foldOf(ws, s.folder),
        cards = g.cards.length;
      g.set(s.folder.id, { x, y: 4, w: chips.get(s) });
      x += chips.get(s) + 2;
      const from = x;
      run(s.ids);
      x = from + (x - from) * f;
      for (const one of [...s.ids.map((id) => g.get(id)), ...g.cards.slice(cards)]) Object.assign(one, { end: x - 2, f });
    };
    kept.forEach(shelve);
    g.rule = ruled ? { x: x + 1, y: 12 } : null;
    if (ruled) x += 11;
    loose.forEach(shelve);
    run(rest);
    g.width = x - 2;
    g.height = 44;
    return g;
  }
  const full = wide - 24,
    tile = (full - 12) / 3,
    stack = Math.ceil(n / 3) * 50,
    pinTop = n || kept.length ? 60 : 38,
    pad = 4;
  pins.forEach((id, i) =>
    g.set(id, {
      x: (i % 3) * (tile + 6),
      y: pinTop + Math.floor(i / 3) * 50,
      w: mix(38, tile, p),
    }),
  );
  let y = pinTop + stack;
  g.gridEnd = y;
  const run = (ids, x, w) => {
    let from = 0;
    for (const id of ids) {
      const block = blockOf(id);
      if (id === block?.[0]) {
        from = y;
        y += pad;
      }
      g.set(id, { x: x + (block ? pad : 0), y, w: mix(38, w - (block ? 2 * pad : 0), p) });
      y += 38;
      if (block && id === block.at(-1)) {
        g.cards.push({ ids: block, x, y: from, w, h: y - 2 + pad - from });
        y += pad;
      }
    }
  };
  const shelve = (s) => {
    const f = foldOf(ws, s.folder),
      cards = g.cards.length,
      head = { x: 0, y, w: full, empty: !s.ids.length };
    g.set(s.folder.id, head);
    y += 38;
    const from = y;
    run(s.ids, 14, full - 14);
    if (head.empty) y += HINT;
    y = from + (y - from) * f;
    for (const one of [...s.ids.map((id) => g.get(id)), ...g.cards.slice(cards)]) Object.assign(one, { end: y, f });
  };
  kept.forEach(shelve);
  g.newY = y;
  y += 38;
  loose.forEach(shelve);
  run(rest, 0, full);
  g.rule = null;
  g.width = full;
  g.height = y;
  return g;
}
function places(id) {
  const { grid, shelves, rest, blocks } = listed(state, null),
    tab = state.tabs.find((t) => t.id === id),
    block = blocks.find((b) => b.includes(id)),
    mates = block ? block.filter((x) => x !== id) : [],
    kept = blocks.filter((b) => b !== block || mates.length > 1),
    lists = [
      { ids: grid, folder: null, grid: true },
      ...shelves.map((s) => ({ ids: s.ids, folder: s.folder.id, shut: !s.folder.open })),
      { ids: rest, folder: null },
    ],
    all = [],
    offer = (list, ids, more) =>
      all.push({ tabs: lists.flatMap((l) => (l === list ? ids : l.ids.filter((x) => x !== id))), id, ...more });
  if (block) {
    const list = lists.find((l) => l.ids.includes(id)),
      from = list.ids.indexOf(block[0]);
    for (let i = 0; i <= mates.length; i++) {
      const next = [...mates.slice(0, i), id, ...mates.slice(i)];
      offer(list, [...list.ids.slice(0, from), ...next, ...list.ids.slice(from + block.length)], { split: next, folder: tab.folder, home: true });
    }
    if (tab.pinned && tab.folder === null) return all;
  }
  const tile = grid.includes(id);
  for (const list of lists) {
    if (tile ? !list.grid && list.folder === null : list.grid) continue;
    const ids = list.ids.filter((x) => x !== id);
    for (let i = list.shut ? ids.length : 0; i <= ids.length; i++) {
      if (kept.some((b) => b.includes(ids[i - 1]) && b.includes(ids[i]))) continue;
      offer(list, [...ids.slice(0, i), id, ...ids.slice(i)], { split: mates, folder: list.folder, shut: list.shut });
    }
  }
  return all;
}
function placeNear(id, x, y, left) {
  const top = across(),
    pin = listed(state, null).grid.includes(id);
  let best,
    least = Infinity;
  for (const { home, shut, ...how } of places(id)) {
    const all = tabGeometry(state, room4tabs, how),
      g = all.get(shut ? how.folder : id),
      dx = g.x + g.w / 2 - x,
      dy = g.y + 18 - y;
    if (pin && !top && (how.folder === null) !== y < all.gridEnd) continue;
    const far =
      (top ? Math.abs(dx) : pin && how.folder === null ? Math.hypot(dx, dy) : Math.abs(dy) + Math.abs(g.x - left) * 0.3) -
      (home ? (top ? g.w / 2 : 19) : 0);
    if (far < least) [best, least] = [how, far];
  }
  return best;
}
return { listed, tabGeometry, placeNear };
})();
