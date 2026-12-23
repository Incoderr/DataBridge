//! Automatic layout of the schema diagram: a layered (Sugiyama) layout,
//! left to right, pure so it is testable.
//!
//! Referenced tables sit left of the tables that point at them. A layer
//! that grows too tall spills into the next one, so a hub with thirty
//! children becomes a block instead of a tower. A foreign key that skips
//! layers reserves a lane in each of them (`Item::card` = `None`), which is
//! the corridor `diagram_route` later runs the edge through; keys to the
//! same column (one `net`) share it. Layers are ordered to minimise
//! crossings, cards are pulled level with their neighbours, and the gap
//! between two layers grows with the number of edges turning in it.
//! Unconnected groups are packed side by side, tables without relations go
//! into a grid below.

use std::collections::{BTreeMap, BTreeSet};

/// One foreign key between two cards; `*_off` is the row's height inside
/// its card. Keys to the same column share a `net`.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub from_off: f32,
    pub to_off: f32,
    pub net: usize,
}

/// Gaps between stacked cards, a card and an edge lane, neighbour lanes.
const GAP_Y: f32 = 44.0;
const GAP_LANE: f32 = 18.0;
const LANE_H: f32 = 12.0;
/// Gap between layers: at least `GAP_X`, more when many edges turn in it.
const GAP_X: f32 = 100.0;
const GAP_X_BASE: f32 = 56.0;
/// Gap between unconnected groups, and between grid columns.
const GAP_GROUP: f32 = 90.0;
const GAP_GRID: f32 = 60.0;
/// Width / height the diagram aims for.
const ASPECT: f32 = 1.6;

/// Top-left origins of cards `w` wide and `heights` tall.
pub fn layout(w: f32, heights: &[f32], links: &[Link]) -> Vec<(f32, f32)> {
    let n = heights.len();
    let mut pos = vec![(0., 0.); n];
    let mut near: Vec<Vec<usize>> = vec![Vec::new(); n];
    for l in links.iter().filter(|l| l.from != l.to) {
        near[l.from].push(l.to);
        near[l.to].push(l.from);
    }

    // Connected groups, each laid out from its own origin.
    let mut seen = vec![false; n];
    let mut groups: Vec<(Vec<usize>, Vec<(f32, f32)>, f32, f32)> = Vec::new();
    for start in 0..n {
        if seen[start] || near[start].is_empty() {
            continue;
        }
        let (mut cards, mut stack) = (Vec::new(), vec![start]);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            cards.push(i);
            for &j in &near[i] {
                if !std::mem::replace(&mut seen[j], true) {
                    stack.push(j);
                }
            }
        }
        cards.sort_unstable();
        let at = |i: usize| cards.binary_search(&i).ok();
        let hs: Vec<f32> = cards.iter().map(|&i| heights[i]).collect();
        let ls: Vec<Link> = links
            .iter()
            .filter(|l| l.from != l.to)
            .filter_map(|l| Some(Link { from: at(l.from)?, to: at(l.to)?, ..*l }))
            .collect();
        let p = layout_group(w, &hs, &ls);
        let right = p.iter().map(|p| p.0 + w).fold(0., f32::max);
        let bottom = p.iter().zip(&hs).map(|(p, h)| p.1 + h).fold(0., f32::max);
        groups.push((cards, p, right, bottom));
    }

    // Shelves of groups, the tallest first.
    groups.sort_by(|a, b| b.3.total_cmp(&a.3).then(a.0[0].cmp(&b.0[0])));
    let area: f32 = groups.iter().map(|g| (g.2 + GAP_GROUP) * (g.3 + GAP_GROUP)).sum();
    let widest = groups.iter().map(|g| g.2).fold(0., f32::max);
    let limit = widest.max((area * ASPECT).sqrt());
    let (mut x, mut y, mut shelf, mut total_w) = (0f32, 0f32, 0f32, 0f32);
    for (cards, p, gw, gh) in &groups {
        if x > 0. && x + gw > limit {
            x = 0.;
            y += shelf + GAP_GROUP;
            shelf = 0.;
        }
        for (&i, p) in cards.iter().zip(p) {
            pos[i] = (x + p.0, y + p.1);
        }
        total_w = total_w.max(x + gw);
        x += gw + GAP_GROUP;
        shelf = shelf.max(*gh);
    }

    // Unrelated tables: a grid under the graph, as wide as the graph.
    let alone: Vec<usize> = (0..n).filter(|&i| near[i].is_empty()).collect();
    let square = (alone.len() as f32).sqrt().ceil() as usize;
    let cols = (((total_w + GAP_GRID) / (w + GAP_GRID)) as usize).max(square).max(3);
    let mut y = if groups.is_empty() { 0. } else { y + shelf + GAP_GROUP };
    for row in alone.chunks(cols) {
        for (c, &i) in row.iter().enumerate() {
            pos[i] = (c as f32 * (w + GAP_GRID), y);
        }
        y += row.iter().map(|&i| heights[i]).fold(0., f32::max) + GAP_Y;
    }
    pos
}

/// A card, or the lane an edge keeps free in a layer it crosses.
struct Item {
    card: Option<usize>,
    h: f32,
    y: f32,
}

/// An edge piece between neighbouring layers: (item, height inside it) in
/// the left layer, then in the right one.
type Piece = ((usize, f32), (usize, f32));

fn layout_group(w: f32, heights: &[f32], links: &[Link]) -> Vec<(f32, f32)> {
    let layer = assign_layers(w, heights, links);
    let count = layer.iter().max().map_or(0, |m| m + 1);
    let mut items: Vec<Item> =
        heights.iter().enumerate().map(|(i, &h)| Item { card: Some(i), h, y: 0. }).collect();
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, &l) in layer.iter().enumerate() {
        layers[l].push(i);
    }

    // Pieces between neighbouring layers; a net has one lane per layer, on
    // either side of its target.
    let mut pieces: Vec<Vec<Piece>> = vec![Vec::new(); count.saturating_sub(1)];
    let mut lanes: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut turning: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); count.saturating_sub(1)];
    for l in links {
        let (a, b) = (layer[l.to], layer[l.from]);
        let rightward = b > a;
        let mut prev = (l.to, l.to_off);
        let mut at = a;
        while at != b {
            let next = if rightward { at + 1 } else { at - 1 };
            let end = if next == b {
                (l.from, l.from_off)
            } else {
                let id = *lanes.entry((l.net, next)).or_insert_with(|| {
                    items.push(Item { card: None, h: LANE_H, y: 0. });
                    // From the middle, so a hub's children fan out evenly.
                    let middle = layers[next].len() / 2;
                    layers[next].insert(middle, items.len() - 1);
                    items.len() - 1
                });
                (id, LANE_H / 2.)
            };
            let gap = at.min(next);
            let piece = if rightward { (prev, end) } else { (end, prev) };
            if !pieces[gap].contains(&piece) {
                pieces[gap].push(piece);
            }
            turning[gap].insert(l.net);
            prev = end;
            at = next;
        }
    }

    order_layers(&mut layers, &pieces, &items);
    place_layers(&layers, &pieces, &mut items);

    let mut out = vec![(0., 0.); heights.len()];
    let mut x = 0.;
    for (k, l) in layers.iter().enumerate() {
        for &i in l {
            if let Some(card) = items[i].card {
                out[card] = (x, items[i].y);
            }
        }
        let nets = turning.get(k).map_or(0, |t| t.len());
        x += w + GAP_X.max(GAP_X_BASE + LANE_H * nets as f32);
    }
    let top = out.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    out.iter_mut().for_each(|p| p.1 = (p.1 - top).round());
    out
}

/// The layer of every card: right of everything it references, in the
/// first layer with room left.
fn assign_layers(w: f32, heights: &[f32], links: &[Link]) -> Vec<usize> {
    let n = heights.len();
    let mut parents: Vec<Vec<usize>> = vec![Vec::new(); n];
    for l in links {
        if !parents[l.from].contains(&l.to) {
            parents[l.from].push(l.to);
        }
    }
    // Cycles: an edge back to a card on the walk's stack is reversed.
    fn walk(i: usize, parents: &[Vec<usize>], state: &mut [u8], done: &mut Vec<usize>, back: &mut Vec<(usize, usize)>) {
        state[i] = 1;
        for &p in &parents[i] {
            match state[p] {
                0 => walk(p, parents, state, done, back),
                1 => back.push((i, p)),
                _ => {}
            }
        }
        state[i] = 2;
        done.push(i);
    }
    let (mut state, mut topo, mut back) = (vec![0u8; n], Vec::new(), Vec::new());
    for i in 0..n {
        if state[i] == 0 {
            walk(i, &parents, &mut state, &mut topo, &mut back);
        }
    }
    for &(c, p) in &back {
        parents[c].retain(|&q| q != p);
        if !parents[p].contains(&c) {
            parents[p].push(c);
        }
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (c, ps) in parents.iter().enumerate() {
        for &p in ps {
            children[p].push(c);
        }
    }

    // Longest chain above each card, by repeated relaxation (acyclic now).
    let mut rank = vec![0usize; n];
    let mut changed = true;
    while changed {
        changed = false;
        for c in 0..n {
            let r = parents[c].iter().map(|&p| rank[p] + 1).max().unwrap_or(0);
            if r != rank[c] {
                rank[c] = r;
                changed = true;
            }
        }
    }

    let slot = |i: usize| heights[i] + GAP_Y;
    let area: f32 = (0..n).map(slot).sum::<f32>() * (w + GAP_X);
    let tallest = (0..n).map(slot).fold(0., f32::max);
    let limit = (area / ASPECT).sqrt().max(tallest).max(600.);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (rank[i], std::cmp::Reverse(children[i].len()), i));
    let mut fill: Vec<f32> = Vec::new();
    let mut layer = vec![0usize; n];
    for i in order {
        let mut l = parents[i].iter().map(|&p| layer[p] + 1).max().unwrap_or(0);
        while fill.get(l).is_some_and(|&f| f + slot(i) > limit) {
            l += 1;
        }
        if fill.len() <= l {
            fill.resize(l + 1, 0.);
        }
        fill[l] += slot(i);
        layer[i] = l;
    }

    // Pull cards right, next to what references them (short edges).
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(layer[i]));
    for i in order {
        let Some(max) = children[i].iter().map(|&c| layer[c] - 1).min() else { continue };
        if children[i].len() < parents[i].len() {
            continue;
        }
        if let Some(l) = (layer[i] + 1..=max).rev().find(|&l| fill[l] + slot(i) <= limit) {
            fill[layer[i]] -= slot(i);
            fill[l] += slot(i);
            layer[i] = l;
        }
    }
    // Drop layers that became empty.
    let used: BTreeSet<usize> = layer.iter().copied().collect();
    layer.iter().map(|l| used.range(..l).count()).collect()
}

/// Order each layer to cross as few edges as possible: barycenter sweeps
/// plus swaps of neighbours, keeping the best arrangement seen.
fn order_layers(layers: &mut [Vec<usize>], pieces: &[Vec<Piece>], items: &[Item]) {
    let mut left: Vec<Vec<(f32, usize, f32)>> = vec![Vec::new(); items.len()];
    let mut right = left.clone();
    let frac = |(i, off): (usize, f32)| off / items[i].h.max(1.);
    for &(a, b) in pieces.iter().flatten() {
        right[a.0].push((frac(a), b.0, frac(b)));
        left[b.0].push((frac(b), a.0, frac(a)));
    }
    let mut ord = vec![0f32; items.len()];
    let number = |layer: &[usize], ord: &mut [f32]| {
        layer.iter().enumerate().for_each(|(k, &i)| ord[i] = k as f32);
    };
    let crossings = |ord: &[f32]| -> usize {
        pieces
            .iter()
            .map(|ps| {
                let ends: Vec<(f32, f32)> =
                    ps.iter().map(|&(a, b)| (ord[a.0] + frac(a), ord[b.0] + frac(b))).collect();
                let mut c = 0;
                for (k, p) in ends.iter().enumerate() {
                    c += ends[k + 1..].iter().filter(|q| (p.0 - q.0) * (p.1 - q.1) < 0.).count();
                }
                c
            })
            .sum()
    };
    // Crossings between the edges of `u` and `v` when `u` is above `v`.
    let pair = |u: &[(f32, usize, f32)], v: &[(f32, usize, f32)], ord: &[f32]| -> usize {
        u.iter()
            .map(|a| v.iter().filter(|b| ord[a.1] + a.2 > ord[b.1] + b.2).count())
            .sum()
    };
    layers.iter().for_each(|l| number(l, &mut ord));
    let mut best = (crossings(&ord), layers.to_vec());
    for sweep in 0..20 {
        let down = sweep % 2 == 0;
        for step in 0..layers.len() {
            let k = if down { step } else { layers.len() - 1 - step };
            let near = if down { &left } else { &right };
            let key = |i: usize| -> f32 {
                let e = &near[i];
                if e.is_empty() {
                    return ord[i];
                }
                e.iter().map(|&(_, j, f)| ord[j] + f).sum::<f32>() / e.len() as f32
            };
            let mut keyed: Vec<(f32, usize)> = layers[k].iter().map(|&i| (key(i), i)).collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            layers[k] = keyed.into_iter().map(|(_, i)| i).collect();
            number(&layers[k], &mut ord);
        }
        for _ in 0..4 {
            let mut swapped = false;
            for layer in layers.iter_mut() {
                for k in 1..layer.len() {
                    let (u, v) = (layer[k - 1], layer[k]);
                    let now = pair(&left[u], &left[v], &ord) + pair(&right[u], &right[v], &ord);
                    let then = pair(&left[v], &left[u], &ord) + pair(&right[v], &right[u], &ord);
                    if then < now {
                        layer.swap(k - 1, k);
                        ord.swap(u, v);
                        swapped = true;
                    }
                }
            }
            if !swapped {
                break;
            }
        }
        let c = crossings(&ord);
        if c < best.0 {
            best = (c, layers.to_vec());
        }
        if best.0 == 0 {
            break;
        }
    }
    layers.clone_from_slice(&best.1);
}

/// Vertical positions: every item as level with its neighbours' rows as the
/// order and the gaps of its layer allow.
fn place_layers(layers: &[Vec<usize>], pieces: &[Vec<Piece>], items: &mut [Item]) {
    // (neighbour, wanted y relative to the neighbour's y, weight)
    let mut near: [Vec<Vec<(usize, f32, f32)>>; 2] = [vec![Vec::new(); items.len()], vec![Vec::new(); items.len()]];
    for &(a, b) in pieces.iter().flatten() {
        let lane = |i: usize| items[i].card.is_none();
        let weight = if lane(a.0) && lane(b.0) { 6. } else if lane(a.0) || lane(b.0) { 2. } else { 1. };
        near[1][a.0].push((b.0, b.1 - a.1, weight));
        near[0][b.0].push((a.0, a.1 - b.1, weight));
    }
    let gap = |a: &Item, b: &Item| match (a.card, b.card) {
        (Some(_), Some(_)) => GAP_Y,
        (None, None) => 0.,
        _ => GAP_LANE,
    };
    for layer in layers {
        let total: f32 = layer.iter().map(|&i| items[i].h + GAP_Y).sum();
        let mut y = -total / 2.;
        for &i in layer {
            items[i].y = y;
            y += items[i].h + GAP_Y;
        }
    }
    const ROUNDS: usize = 24;
    for round in 0..ROUNDS {
        let down = round % 2 == 0;
        let last = round + 4 >= ROUNDS;
        for step in 0..layers.len() {
            let layer = &layers[if down { step } else { layers.len() - 1 - step }];
            // Offsets of the tightest stacking; what is left to choose is a
            // non-decreasing shift per item, fitted by pooling neighbours.
            let mut off = 0.;
            let mut pools: Vec<(f32, f32, usize)> = Vec::new(); // (mean, weight, len)
            let mut offs = Vec::with_capacity(layer.len());
            for (k, &i) in layer.iter().enumerate() {
                if k > 0 {
                    let above = &items[layer[k - 1]];
                    off += above.h + gap(above, &items[i]);
                }
                offs.push(off);
                let (mut sum, mut weight) = (0., 0.);
                for side in 0..2 {
                    if last || side == if down { 0 } else { 1 } {
                        for &(j, d, w) in &near[side][i] {
                            sum += (items[j].y + d) * w;
                            weight += w;
                        }
                    }
                }
                let (want, weight) = if weight > 0. { (sum / weight, weight) } else { (items[i].y, 0.1) };
                let mut pool = (want - off, weight, 1);
                while let Some(&(m, w, len)) = pools.last() {
                    if m <= pool.0 {
                        break;
                    }
                    pool = ((m * w + pool.0 * pool.1) / (w + pool.1), w + pool.1, len + pool.2);
                    pools.pop();
                }
                pools.push(pool);
            }
            let shifts = pools.iter().flat_map(|&(m, _, len)| std::iter::repeat_n(m, len));
            for ((&i, off), shift) in layer.iter().zip(&offs).zip(shifts) {
                items[i].y = off + shift;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 224.;

    fn link(from: usize, to: usize) -> Link {
        Link { from, to, from_off: 63., to_off: 41., net: to }
    }

    fn assert_apart(pos: &[(f32, f32)], hs: &[f32]) {
        for i in 0..pos.len() {
            for j in i + 1..pos.len() {
                let (a, b) = (pos[i], pos[j]);
                let hit = a.0 < b.0 + W && b.0 < a.0 + W && a.1 < b.1 + hs[j] && b.1 < a.1 + hs[i];
                assert!(!hit, "{i} / {j}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn referenced_tables_sit_left_and_nothing_overlaps() {
        // users, orders, products, sessions, user_summary
        let hs = [162., 140., 162., 118., 118.];
        let pos = layout(W, &hs, &[link(1, 0), link(3, 0)]);
        assert!(pos[0].0 < pos[1].0 && pos[1].0 == pos[3].0, "{pos:?}");
        // Unrelated tables below the whole graph.
        let bottom = [0, 1, 3].iter().map(|&i: &usize| pos[i].1 + hs[i]).fold(0., f32::max);
        assert!(pos[2].1 >= bottom && pos[4].1 >= bottom);
        assert_apart(&pos, &hs);
    }

    #[test]
    fn chains_cycles_and_self_references_stay_finite() {
        let hs = [50.; 4];
        let pos = layout(W, &hs, &[link(1, 0), link(2, 1), link(0, 2), link(3, 3), link(2, 0)]);
        assert!(pos.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        assert_apart(&pos, &hs);
        // A self-reference alone does not make a table part of the graph.
        assert!(pos[3].1 > pos[0].1.max(pos[1].1).max(pos[2].1));
        // No relations at all: a plain grid from the origin.
        assert_eq!(layout(W, &hs, &[])[0], (0., 0.));
        assert!(layout(W, &[], &[]).is_empty());
    }

    #[test]
    fn a_hub_with_many_children_is_a_block_not_a_tower() {
        let hs = [160.; 31];
        let links: Vec<Link> = (1..31).map(|i| link(i, 0)).collect();
        let pos = layout(W, &hs, &links);
        assert_apart(&pos, &hs);
        let right = pos.iter().map(|p| p.0 + W).fold(0., f32::max);
        let bottom = pos.iter().map(|p| p.1 + 160.).fold(0., f32::max);
        assert!(bottom < right * 1.5, "{right} x {bottom}");
        assert!(pos[1..].iter().all(|p| p.0 > pos[0].0));
    }
}
