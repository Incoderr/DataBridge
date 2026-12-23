//! Edge routing of the schema diagram: orthogonal lines that go around the
//! cards and never run on top of each other. Pure, so it is testable, and
//! independent of how the cards got where they are (automatic layout or
//! dragged by hand).
//!
//! Two steps. [`route`] first finds every edge a path on a sparse grid (the
//! lines just outside each card, and the rows the edges start from) with
//! A*: length, bends, crossings and sharing a line with another edge cost,
//! running through a card costs so much that it only happens when a card is
//! dropped on top of another. Then `spread` pulls the paths apart: pieces
//! that share a corridor get lanes of their own, ordered so that they cross
//! as little as possible and centered in the free space.
//!
//! Edges to the same column form one `net`. They mean the same thing at
//! that end, so they may join into one trunk; edges of different nets only
//! ever meet at a right angle.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// A card in diagram space: (left, top, right, bottom).
pub type Rect = (f32, f32, f32, f32);

/// One foreign key: the cards it joins and the height of the row at each
/// end, all in diagram space.
#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub from_y: f32,
    pub to_y: f32,
    pub net: usize,
}

/// Distance of the grid lines from the cards, and the least a spread lane
/// keeps.
const MARGIN: f32 = 14.0;
const CLEAR: f32 = 10.0;
/// Distance between neighbouring lanes.
const LANE: f32 = 12.0;
/// Free space wider than this is not centered in: the line stays put.
const WIDE: f32 = 220.0;
/// Two nets leaving one row on the same side start this far apart.
const PORT_STEP: f32 = 6.0;

// Path costs, in px of extra length one is worth.
const BEND: f32 = 40.0;
const CROSSING: f32 = 60.0;
const SHARED: f32 = 0.5;
const THROUGH_CARD: f32 = 30.0;
/// Following the trunk of the own net is cheaper than a line of its own.
const TRUNK: f32 = 0.8;

/// The corners of every edge, from the referencing row to the referenced
/// one. Pieces alternate horizontal / vertical, both ends horizontal.
pub fn route(cards: &[Rect], edges: &[Edge]) -> Vec<Vec<(f32, f32)>> {
    if edges.is_empty() {
        return Vec::new();
    }
    let mut grid = Grid::new(cards, edges);
    // Short edges first: they have the least choice.
    let mut order: Vec<usize> = (0..edges.len()).collect();
    let length = |e: &Edge| {
        let (a, b) = (cards[e.from], cards[e.to]);
        (a.0 - b.0).abs() + (e.from_y - e.to_y).abs()
    };
    order.sort_by(|&a, &b| length(&edges[a]).total_cmp(&length(&edges[b])).then(a.cmp(&b)));
    let mut paths: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    // The second round knows where everybody else went; huge schemas do
    // without it.
    for _ in 0..if edges.len() > 150 { 1 } else { 2 } {
        for &i in &order {
            let old = std::mem::take(&mut paths[i]);
            grid.mark(&old, edges[i].net, false);
            paths[i] = grid.find(cards, &edges[i]);
            grid.mark(&paths[i], edges[i].net, true);
        }
    }
    let raw = edges.iter().zip(&paths).map(|(e, path)| grid.corners(cards, e, path)).collect();
    spread(cards, edges, raw)
}

// ---------------- step 1: paths on the grid ----------------

/// Which nets use a grid piece (net, how many of its edges).
type Users = Vec<(usize, u32)>;

struct Grid {
    xs: Vec<f32>,
    ys: Vec<f32>,
    /// Pieces that run through a card (or closer than `MARGIN` to it) and
    /// the nets on them, by the node at their left / top end.
    h_card: Vec<bool>,
    v_card: Vec<bool>,
    h_users: Vec<Users>,
    v_users: Vec<Users>,
    // A* scratch, by state = node * 2 + (1 when moving vertically).
    cost: Vec<f32>,
    prev: Vec<usize>,
    touched: Vec<usize>,
}

/// Position of `v` on a sorted axis that contains it.
fn at(axis: &[f32], v: f32) -> usize {
    axis.partition_point(|&a| a < v - 0.01).min(axis.len() - 1)
}

fn axis(mut v: Vec<f32>) -> Vec<f32> {
    v.sort_by(f32::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    v
}

impl Grid {
    fn new(cards: &[Rect], edges: &[Edge]) -> Self {
        let xs = axis(cards.iter().flat_map(|r| [r.0 - MARGIN, r.2 + MARGIN]).collect());
        let ys = axis(
            cards
                .iter()
                .flat_map(|r| [r.1 - MARGIN, r.3 + MARGIN])
                .chain(edges.iter().flat_map(|e| [e.from_y, e.to_y]))
                .collect(),
        );
        let n = xs.len() * ys.len();
        let (mut h_card, mut v_card) = (vec![false; n], vec![false; n]);
        for r in cards {
            let (x0, x1) = (at(&xs, r.0 - MARGIN), at(&xs, r.2 + MARGIN));
            let (y0, y1) = (at(&ys, r.1 - MARGIN), at(&ys, r.3 + MARGIN));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let node = y * xs.len() + x;
                    h_card[node] |= x < x1 && y > y0 && y < y1;
                    v_card[node] |= y < y1 && x > x0 && x < x1;
                }
            }
        }
        Self {
            h_card,
            v_card,
            h_users: vec![Vec::new(); n],
            v_users: vec![Vec::new(); n],
            cost: vec![f32::INFINITY; n * 2],
            prev: vec![usize::MAX; n * 2],
            touched: Vec::new(),
            xs,
            ys,
        }
    }

    fn xy(&self, node: usize) -> (f32, f32) {
        (self.xs[node % self.xs.len()], self.ys[node / self.xs.len()])
    }

    /// Add or remove a path's nodes from the usage maps.
    fn mark(&mut self, path: &[usize], net: usize, add: bool) {
        for w in path.windows(2) {
            let (a, b) = (w[0].min(w[1]), w[0].max(w[1]));
            let users = if b - a == 1 { &mut self.h_users[a] } else { &mut self.v_users[a] };
            match users.iter().position(|u| u.0 == net) {
                Some(k) if add => users[k].1 += 1,
                Some(k) if users[k].1 > 1 => users[k].1 -= 1,
                Some(k) => drop(users.swap_remove(k)),
                None if add => users.push((net, 1)),
                None => {}
            }
        }
    }

    /// The cheapest way from either side of one card to either side of the
    /// other, as grid nodes.
    fn find(&mut self, cards: &[Rect], e: &Edge) -> Vec<usize> {
        let w = self.xs.len();
        let nodes = |card: Rect, y: f32| {
            let row = at(&self.ys, y) * w;
            [row + at(&self.xs, card.0 - MARGIN), row + at(&self.xs, card.2 + MARGIN)]
        };
        let starts = nodes(cards[e.from], e.from_y);
        let goals = nodes(cards[e.to], e.to_y);
        let goal_xy = goals.map(|g| self.xy(g));
        // Never more than the real cost: nothing is cheaper than a trunk,
        // and the bends still needed to arrive horizontally are certain.
        let left = |(x, y): (f32, f32), vertical: bool| {
            let away = goal_xy.iter().map(|g| (g.0 - x).abs() + (g.1 - y).abs()).fold(f32::MAX, f32::min);
            let bends = if vertical { 1. } else if y != goal_xy[0].1 { 2. } else { 0. };
            away * TRUNK + bends * BEND
        };
        for s in self.touched.drain(..) {
            self.cost[s] = f32::INFINITY;
        }
        // Total estimate in 1/16 px, so it can be a heap key.
        let key = |v: f32| Reverse((v * 16.) as u64);
        let mut heap = BinaryHeap::new();
        for s in starts {
            self.cost[s * 2] = 0.;
            self.prev[s * 2] = usize::MAX;
            self.touched.push(s * 2);
            heap.push((key(left(self.xy(s), false)), Reverse(s * 2), 0f32.to_bits()));
        }
        let mut end = None;
        while let Some((_, Reverse(state), bits)) = heap.pop() {
            let cost = f32::from_bits(bits);
            if cost > self.cost[state] {
                continue;
            }
            let (node, vertical) = (state / 2, state % 2 == 1);
            // The last piece enters the card horizontally.
            if goals.contains(&node) && !vertical {
                end = Some(state);
                break;
            }
            let (x, y) = (node % w, node / w);
            let mut go = |next: usize, step: f32| {
                let c = cost + step;
                if c + 0.01 < self.cost[next] {
                    self.cost[next] = c;
                    self.prev[next] = state;
                    self.touched.push(next);
                    let (nx, ny) = (next / 2 % w, next / 2 / w);
                    let h = left((self.xs[nx], self.ys[ny]), next % 2 == 1);
                    heap.push((key(c + h), Reverse(next), c.to_bits()));
                }
            };
            go(state ^ 1, BEND);
            let moves = if vertical {
                [(y > 0).then(|| (node - w, node - w)), (y + 1 < self.ys.len()).then(|| (node + w, node))]
            } else {
                [(x > 0).then(|| (node - 1, node - 1)), (x + 1 < w).then(|| (node + 1, node))]
            };
            for (next, piece) in moves.into_iter().flatten() {
                let (len, card, users) = if vertical {
                    (self.ys[piece / w + 1] - self.ys[piece / w], self.v_card[piece], &self.v_users[piece])
                } else {
                    (self.xs[piece % w + 1] - self.xs[piece % w], self.h_card[piece], &self.h_users[piece])
                };
                let own = users.iter().any(|u| u.0 == e.net);
                let others = users.len() - own as usize;
                let mut rate = if own { TRUNK } else { 1. } + SHARED * others.min(4) as f32;
                if card {
                    rate += THROUGH_CARD;
                }
                // Lines passing across the node we step onto.
                let (nx, ny) = (next % w, next / w);
                let (before, after) = if vertical {
                    ((nx > 0).then(|| &self.h_users[next - 1]), &self.h_users[next])
                } else {
                    ((ny > 0).then(|| &self.v_users[next - w]), &self.v_users[next])
                };
                let across = before.map_or(0, |b| {
                    b.iter().filter(|u| u.0 != e.net && after.iter().any(|v| v.0 == u.0)).count()
                });
                go(next * 2 + vertical as usize, len * rate + CROSSING * across as f32);
            }
        }
        let mut path = Vec::new();
        let mut state = end.unwrap_or(usize::MAX);
        while state != usize::MAX {
            if path.last() != Some(&(state / 2)) {
                path.push(state / 2);
            }
            state = self.prev[state];
        }
        path.reverse();
        path
    }

    /// The corner points of a path, with the ends on the cards' sides.
    fn corners(&self, cards: &[Rect], e: &Edge, path: &[usize]) -> Vec<(f32, f32)> {
        let side = |card: Rect, x: f32| if x < (card.0 + card.2) / 2. { card.0 } else { card.2 };
        let first = path.first().map_or((cards[e.from].2, e.from_y), |&n| self.xy(n));
        let last = path.last().map_or((cards[e.to].0, e.to_y), |&n| self.xy(n));
        // The grid's heights, not the edge's: they may differ by a rounding
        // error, and the pieces have to be exactly level.
        let mut pts = vec![(side(cards[e.from], first.0), first.1)];
        let tail = (side(cards[e.to], last.0), last.1);
        for p in path.iter().map(|&n| self.xy(n)).chain([tail]) {
            let k = pts.len();
            if k >= 2 {
                let (a, b) = (pts[k - 2], pts[k - 1]);
                if (a.0 == b.0 && b.0 == p.0) || (a.1 == b.1 && b.1 == p.1) {
                    pts.pop();
                }
            }
            if pts.last() != Some(&p) {
                pts.push(p);
            }
        }
        // A row that references itself folds onto its own start.
        if pts.len() % 2 == 1 {
            let (a, b) = (pts[0], tail);
            let x = (first.0 + last.0) / 2.;
            return vec![a, (x, a.1), (x, b.1), b];
        }
        pts
    }
}

// ---------------- step 2: a lane for everyone ----------------

/// Pieces of one net on one line: they move together.
struct Line {
    net: usize,
    pos: f32,
    /// Extent along the line.
    span: (f32, f32),
    /// Where it may move without touching a card.
    range: (f32, f32),
    fixed: bool,
    /// Pieces leaving it at a right angle: (where, towards higher values).
    arms: Vec<(f32, bool)>,
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn spread(cards: &[Rect], edges: &[Edge], mut routes: Vec<Vec<(f32, f32)>>) -> Vec<Vec<(f32, f32)>> {
    offset_ports(edges, &mut routes);
    bend_level_ends(edges, &mut routes);
    // Moving the vertical pieces changes the extent of the horizontal ones
    // and back; two rounds usually settle it, a crowded spot takes more.
    let mut best = (usize::MAX, Vec::new());
    for round in 1..=6 {
        for vertical in [true, false] {
            spread_axis(cards, edges, &mut routes, vertical);
        }
        if round >= 2 {
            let left = overlaps(edges, &routes);
            if left < best.0 {
                best = (left, routes.clone());
            }
            if left == 0 {
                break;
            }
        }
    }
    best.1.into_iter().map(tidy).collect()
}

/// How many pieces of different nets still run on top of each other.
fn overlaps(edges: &[Edge], routes: &[Vec<(f32, f32)>]) -> usize {
    // (vertical, across, from, to, net), sorted by where they are.
    let mut all: Vec<(bool, f32, f32, f32, usize)> = Vec::new();
    for (e, r) in edges.iter().zip(routes) {
        for (i, w) in r.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            all.push(if i % 2 == 1 {
                (true, a.0, a.1.min(b.1), a.1.max(b.1), e.net)
            } else {
                (false, a.1, a.0.min(b.0), a.0.max(b.0), e.net)
            });
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    all.iter()
        .enumerate()
        .map(|(k, a)| {
            all[k + 1..]
                .iter()
                .take_while(|b| b.0 == a.0 && b.1 - a.1 < 2.)
                .filter(|b| b.4 != a.4 && a.2.max(b.2) + 1. < a.3.min(b.3))
                .count()
        })
        .sum()
}

/// Different nets on the same side of the same row start side by side.
fn offset_ports(edges: &[Edge], routes: &mut [Vec<(f32, f32)>]) {
    let mut ports: HashMap<(usize, i32, bool), Vec<usize>> = HashMap::new();
    let key = |card: usize, y: f32, p: (f32, f32), q: (f32, f32)| (card, y.round() as i32, q.0 > p.0);
    let ends = |e: &Edge, r: &[(f32, f32)]| {
        let n = r.len();
        [key(e.from, e.from_y, r[0], r[1]), key(e.to, e.to_y, r[n - 1], r[n - 2])]
    };
    for (e, r) in edges.iter().zip(routes.iter()) {
        for k in ends(e, r) {
            let nets = ports.entry(k).or_default();
            if !nets.contains(&e.net) {
                nets.push(e.net);
                nets.sort_unstable();
            }
        }
    }
    for (e, r) in edges.iter().zip(routes.iter_mut()) {
        let shift = ends(e, r).map(|k| {
            let nets = &ports[&k];
            let i = nets.iter().position(|&n| n == e.net).unwrap_or(0) as f32;
            ((i - (nets.len() - 1) as f32 / 2.) * PORT_STEP).clamp(-9., 9.)
        });
        let n = r.len();
        if n == 2 {
            // A straight line has one height; only bend it if it must.
            if shift[0] != shift[1] {
                let x = (r[0].0 + r[1].0) / 2.;
                *r = vec![r[0], (x, r[0].1), (x, r[1].1), r[1]];
            } else {
                r.iter_mut().for_each(|p| p.1 += shift[0]);
                continue;
            }
        }
        let n = r.len();
        r[0].1 += shift[0];
        r[1].1 += shift[0];
        r[n - 2].1 += shift[1];
        r[n - 1].1 += shift[1];
    }
}

/// The ends of an edge stay level with their rows, so two nets whose rows
/// happen to be at the same height would run on top of each other. The one
/// with the longer way keeps just a stub there; the rest of the piece is
/// free to move to a lane of its own.
fn bend_level_ends(edges: &[Edge], routes: &mut [Vec<(f32, f32)>]) {
    // (net, height, from, to) of every end piece.
    let ends = |routes: &[Vec<(f32, f32)>]| -> Vec<(usize, f32, f32, f32)> {
        let piece = |net: usize, a: (f32, f32), b: (f32, f32)| (net, a.1, a.0.min(b.0), a.0.max(b.0));
        edges
            .iter()
            .zip(routes)
            .flat_map(|(e, r)| {
                let n = r.len();
                [piece(e.net, r[0], r[1]), piece(e.net, r[n - 2], r[n - 1])]
            })
            .collect()
    };
    let all = ends(routes);
    let mut bend: Vec<(usize, f32)> = Vec::new();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let clash = a.0 != b.0 && (a.1 - b.1).abs() < LANE / 2. && a.2.max(b.2) < a.3.min(b.3);
            let is_bent = |p: &(usize, f32, f32, f32)| bend.contains(&(p.0, p.1));
            if clash && !is_bent(a) && !is_bent(b) {
                let long = if a.3 - a.2 > b.3 - b.2 { a } else { b };
                bend.push((long.0, long.1));
            }
        }
    }
    for (e, r) in edges.iter().zip(routes.iter_mut()) {
        for _ in 0..2 {
            // Both ends, by turning the route around.
            let (a, b) = (r[0], r[1]);
            let stub = a.0 + MARGIN * (b.0 - a.0).signum();
            if bend.contains(&(e.net, a.1)) && (b.0 - a.0).abs() > MARGIN * 3. {
                r.splice(1..1, [(stub, a.1), (stub, a.1)]);
            }
            r.reverse();
        }
    }
}

fn spread_axis(cards: &[Rect], edges: &[Edge], routes: &mut [Vec<(f32, f32)>], vertical: bool) {
    // Coordinates across and along the lines being moved.
    let split = |p: (f32, f32)| if vertical { (p.0, p.1) } else { (p.1, p.0) };
    let first = vertical as usize;
    let mut pieces: Vec<(usize, usize)> = Vec::new(); // (route, index of its first point)
    let mut lines: Vec<Line> = Vec::new();
    for (r, pts) in routes.iter().enumerate() {
        for i in (first..pts.len() - 1).step_by(2) {
            let ((pos, a), (_, b)) = (split(pts[i]), split(pts[i + 1]));
            let mut arms = Vec::new();
            if i > 0 {
                arms.push((a, split(pts[i - 1]).0 > pos));
            }
            if i + 2 < pts.len() {
                arms.push((b, split(pts[i + 2]).0 > pos));
            }
            let fixed = !vertical && (i == 0 || i + 2 == pts.len());
            let span = (a.min(b), a.max(b));
            pieces.push((r, i));
            lines.push(Line { net: edges[r].net, pos, span, range: free_range(cards, vertical, pos, span), fixed, arms });
        }
    }

    // One net in one corridor is one trunk. A trunk may only grow while it
    // keeps some free space in common.
    let mut parent: Vec<usize> = (0..lines.len()).collect();
    for i in 0..lines.len() {
        for j in i + 1..lines.len() {
            let (a, b) = (find(&mut parent, i), find(&mut parent, j));
            let (p, q) = (&lines[a], &lines[b]);
            if a == b || p.net != q.net || p.span.0 > q.span.1 + 0.5 || q.span.0 > p.span.1 + 0.5 {
                continue;
            }
            let same = (p.pos - q.pos).abs() < 0.5;
            // A bent end (`bend_level_ends`) only touches its stub.
            if p.fixed != q.fixed && p.span.0.max(q.span.0) + 1. > p.span.1.min(q.span.1) {
                continue;
            }
            let range = (p.range.0.max(q.range.0), p.range.1.min(q.range.1));
            // Both must be able to reach the other's place, or a short jog in
            // the open would tie trunks on two sides of a card together.
            let reach = |pos: f32| pos >= range.0 && pos <= range.1;
            if !same && (p.fixed || q.fixed || !reach(p.pos) || !reach(q.pos)) {
                continue;
            }
            let fixed_pos = if q.fixed { q.pos } else { p.pos };
            let span = (p.span.0.min(q.span.0), p.span.1.max(q.span.1));
            let fixed = p.fixed || q.fixed;
            let mut arms = std::mem::take(&mut lines[b].arms);
            parent[b] = a;
            let line = &mut lines[a];
            line.arms.append(&mut arms);
            (line.span, line.range, line.fixed, line.pos) = (span, range, fixed, fixed_pos);
        }
    }
    let roots: Vec<usize> = (0..lines.len()).filter(|&i| parent[i] == i).collect();
    for &i in &roots {
        let l = &mut lines[i];
        if l.fixed || l.range.0 > l.range.1 {
            l.range = (l.pos, l.pos);
        }
        l.arms.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        l.arms.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && a.1 == b.1);
    }

    // Lines that could get in each other's way are placed together.
    let meet = |a: &Line, b: &Line| {
        a.span.0 < b.span.1 + LANE / 2.
            && b.span.0 < a.span.1 + LANE / 2.
            && a.range.0 < b.range.1 + LANE
            && b.range.0 < a.range.1 + LANE
            && !(a.fixed && b.fixed)
    };
    let mut cluster: Vec<usize> = (0..lines.len()).collect();
    for (k, &i) in roots.iter().enumerate() {
        for &j in &roots[k + 1..] {
            if meet(&lines[i], &lines[j]) {
                let (a, b) = (find(&mut cluster, i), find(&mut cluster, j));
                cluster[a] = b;
            }
        }
    }
    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for &i in &roots {
        clusters.entry(find(&mut cluster, i)).or_default().push(i);
    }
    for members in clusters.into_values() {
        let group: Vec<&Line> = members.iter().map(|&i| &lines[i]).collect();
        let placed = place(&group, &meet);
        for (&i, pos) in members.iter().zip(placed) {
            lines[i].pos = pos;
        }
    }

    for (k, &(r, i)) in pieces.iter().enumerate() {
        let pos = lines[find(&mut parent, k)].pos;
        for p in &mut routes[r][i..i + 2] {
            if vertical { p.0 = pos } else { p.1 = pos }
        }
    }
}

/// How far a line at `pos` can move sideways before it touches a card.
fn free_range(cards: &[Rect], vertical: bool, pos: f32, span: (f32, f32)) -> (f32, f32) {
    // In the open, no further than a corridor's width.
    let mut range = (pos - WIDE / 2., pos + WIDE / 2.);
    for &(l, t, r, b) in cards {
        let ((near, far), (lo, hi)) = if vertical { ((l, r), (t, b)) } else { ((t, b), (l, r)) };
        if hi + CLEAR / 2. <= span.0 || lo - CLEAR / 2. >= span.1 {
            continue;
        }
        if far <= pos {
            range.0 = range.0.max(far + CLEAR);
        } else if near >= pos {
            range.1 = range.1.min(near - CLEAR);
        }
    }
    range
}

/// How often the lanes of a crowded corridor may be narrowed.
const ROUNDS: usize = 12;

/// Positions for lines that share a corridor.
fn place(lines: &[&Line], meet: &dyn Fn(&Line, &Line) -> bool) -> Vec<f32> {
    let n = lines.len();
    // What it costs to put `a` before `b`: arms that have to cross the
    // other line, or that would end up on top of each other.
    let before = |a: &Line, b: &Line| -> u32 {
        if a.range.0 + LANE / 2. > b.range.1 && b.range.0 + LANE / 2. <= a.range.1 {
            return 1000;
        }
        let mut c = 0;
        let inside = |t: f32, l: &Line| t > l.span.0 + 0.5 && t < l.span.1 - 0.5;
        c += a.arms.iter().filter(|(t, up)| *up && inside(*t, b)).count() as u32;
        c += b.arms.iter().filter(|(t, up)| !*up && inside(*t, a)).count() as u32;
        for (t, up) in &a.arms {
            c += 20 * b.arms.iter().filter(|(s, o)| *up && !*o && (s - t).abs() < LANE / 2.).count() as u32;
        }
        c
    };
    let mut worse = vec![0i64; n * n]; // [a * n + b] > 0: b wants to go first
    let mut meets = vec![false; n * n];
    for a in 0..n {
        for b in a + 1..n {
            if meet(lines[a], lines[b]) {
                let d = before(lines[a], lines[b]) as i64 - before(lines[b], lines[a]) as i64;
                (worse[a * n + b], worse[b * n + a]) = (d, -d);
                (meets[a * n + b], meets[b * n + a]) = (true, true);
            }
        }
    }
    // Take the line with the least reason to wait for another one.
    let mut rest: Vec<usize> = (0..n).collect();
    rest.sort_by(|&a, &b| lines[a].pos.total_cmp(&lines[b].pos).then(lines[a].net.cmp(&lines[b].net)));
    let mut wait: Vec<i64> = (0..n).map(|a| (0..n).map(|b| worse[a * n + b].max(0)).sum()).collect();
    let mut order = Vec::with_capacity(n);
    while !rest.is_empty() {
        let k = (0..rest.len()).min_by_key(|&k| (wait[rest[k]], k)).unwrap_or(0);
        let i = rest.remove(k);
        rest.iter().for_each(|&a| wait[a] -= worse[a * n + i].max(0));
        order.push(i);
    }

    // The order with the fewest crossings may not fit where corridors of
    // different width overlap; whoever runs out of space first going first
    // fits whenever anything does.
    let (pos, gap) = settle(lines, &order, &meets);
    if gap >= LANE / 2. {
        return pos;
    }
    let rank = |i: usize| order.iter().position(|&j| j == i);
    let mut by_limit = order.clone();
    by_limit.sort_by(|&a, &b| lines[a].range.1.total_cmp(&lines[b].range.1).then(rank(a).cmp(&rank(b))));
    let (other, other_gap) = settle(lines, &by_limit, &meets);
    if other_gap > gap { other } else { pos }
}

/// Positions for lines in a given order, centered as a bundle, and the
/// smallest distance between two that meet.
fn settle(lines: &[&Line], order: &[usize], meets: &[bool]) -> (Vec<f32>, f32) {
    let n = lines.len();
    let before = |k: usize| order[..k].iter().copied().filter(move |&j| meets[order[k] * n + j]);
    let after = |k: usize| order[k + 1..].iter().copied().filter(move |&j| meets[order[k] * n + j]);
    let (mut ahead, mut behind) = (vec![0usize; n], vec![0usize; n]);
    for (k, &i) in order.iter().enumerate() {
        ahead[i] = before(k).map(|j| ahead[j] + 1).max().unwrap_or(0);
    }
    for (k, &i) in order.iter().enumerate().rev() {
        behind[i] = after(k).map(|j| behind[j] + 1).max().unwrap_or(0);
    }
    let want = |i: usize, sep: f32| {
        let l = lines[i];
        let home = if l.range.1 - l.range.0 < WIDE - 1. {
            (l.range.0 + l.range.1) / 2.
        } else {
            l.pos.clamp(l.range.0 + MARGIN, l.range.1 - MARGIN)
        };
        home + (ahead[i] as f32 - behind[i] as f32) / 2. * sep
    };

    // The widest spacing that fits, narrowed only around lines that are out
    // of room.
    let mut sep = vec![LANE; n];
    let mut pos = vec![0f32; n];
    for _ in 0..ROUNDS {
        let mut max = vec![0f32; n];
        for (k, &i) in order.iter().enumerate().rev() {
            max[i] = after(k).map(|j| max[j] - sep[i].min(sep[j])).fold(lines[i].range.1, f32::min);
        }
        let mut tight = vec![false; n];
        for (k, &i) in order.iter().enumerate() {
            let min = before(k).map(|j| pos[j] + sep[i].min(sep[j])).fold(lines[i].range.0, f32::max);
            if min > max[i] + 0.01 {
                tight[i] = true;
                before(k).chain(after(k)).for_each(|j| tight[j] = true);
            }
            pos[i] = want(i, sep[i]).min(max[i]).max(min);
        }
        if !tight.contains(&true) {
            break;
        }
        (0..n).filter(|&i| tight[i]).for_each(|i| sep[i] *= 0.8);
    }
    // Out of room: stay off the cards rather than off each other.
    for (p, l) in pos.iter_mut().zip(lines) {
        *p = p.min(l.range.1).max(l.range.0);
    }
    let mut gap = f32::INFINITY;
    for (k, &i) in order.iter().enumerate() {
        gap = before(k).map(|j| (pos[i] - pos[j]).abs()).fold(gap, f32::min);
    }
    (pos, gap)
}

/// Drop corners that spreading made redundant.
fn tidy(pts: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
    let same = |a: f32, b: f32| (a - b).abs() < 0.05;
    for p in pts {
        if out.last().is_some_and(|q| same(q.0, p.0) && same(q.1, p.1)) {
            continue;
        }
        while let [.., a, b] = out[..] {
            if (same(a.0, b.0) && same(b.0, p.0)) || (same(a.1, b.1) && same(b.1, p.1)) {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

/// Pairs of edges of different nets that run on top of each other, and
/// edges that run through a card: what the router exists to avoid.
#[cfg(test)]
pub fn problems(cards: &[Rect], edges: &[Edge], routes: &[Vec<(f32, f32)>]) -> Vec<String> {
    let mut bad = Vec::new();
    let segs = |r: &[(f32, f32)]| -> Vec<(bool, f32, f32, f32, bool)> {
        r.windows(2)
            .enumerate()
            .map(|(k, w)| {
                let v = (w[0].0 - w[1].0).abs() < 0.05;
                let (p, a, b) = if v { (w[0].0, w[0].1, w[1].1) } else { (w[0].1, w[0].0, w[1].0) };
                (v, p, a.min(b), a.max(b), k == 0 || k + 2 == r.len())
            })
            .collect()
    };
    let all: Vec<_> = routes.iter().map(|r| segs(r)).collect();
    for (i, a) in all.iter().enumerate() {
        for &(v, p, lo, hi, end) in a {
            for (c, &(l, t, r, b)) in cards.iter().enumerate() {
                let hit = if v { p > l && p < r && lo < b && hi > t } else { p > t && p < b && lo < r && hi > l };
                if hit {
                    bad.push(format!("edge {i} runs through card {c}"));
                }
            }
            for (j, b) in all.iter().enumerate().skip(i + 1) {
                for &(w, q, lo2, hi2, end2) in b {
                    if edges[i].net != edges[j].net && v == w && (p - q).abs() < 2. && lo.max(lo2) + 1. < hi.min(hi2) {
                        bad.push(format!(
                            "edges {i} and {j} overlap at {p} / {q} ({}..{}), vertical {v}, ends {end} {end2}",
                            lo.max(lo2),
                            hi.min(hi2)
                        ));
                    }
                }
            }
        }
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(from: usize, to: usize, from_y: f32, to_y: f32) -> Edge {
        Edge { from, to, from_y, to_y, net: to }
    }

    #[test]
    fn edges_go_around_cards() {
        let cards = [(0., 0., 224., 200.), (350., 0., 574., 200.), (700., 0., 924., 200.)];
        let edges = [edge(2, 0, 60., 40.)];
        let r = route(&cards, &edges);
        assert!(problems(&cards, &edges, &r).is_empty(), "{r:?}");
        assert_eq!((r[0][0], *r[0].last().unwrap()), ((700., 60.), (224., 40.)));
    }

    #[test]
    fn different_targets_get_their_own_lanes() {
        // Two parents left, two children right, every child points at both.
        let cards =
            [(0., 0., 224., 150.), (0., 200., 224., 350.), (344., 0., 568., 150.), (344., 200., 568., 350.)];
        let edges = [edge(2, 0, 63., 41.), edge(2, 1, 85., 241.), edge(3, 0, 263., 41.), edge(3, 1, 285., 241.)];
        let r = route(&cards, &edges);
        assert!(problems(&cards, &edges, &r).is_empty(), "{r:?}");
    }

    #[test]
    fn one_row_with_two_nets_and_self_references() {
        let cards = [(0., 0., 224., 150.), (0., 200., 224., 350.), (344., 0., 568., 150.)];
        let edges = [edge(2, 0, 63., 41.), edge(2, 1, 63., 241.), edge(2, 2, 85., 41.)];
        let r = route(&cards, &edges);
        assert!(problems(&cards, &edges, &r).is_empty(), "{r:?}");
        assert!(r[2].len() >= 4);
    }

    /// Generated schemas (hubs, chains, the odd cycle), laid out and routed:
    /// no line under a card, none on top of another.
    #[test]
    fn laid_out_schemas_have_no_overlaps() {
        use crate::ui::diagram_layout::{Link, layout};
        let mut seed = 12345u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for round in 0..25 {
            let n = 4 + next(26);
            let rows: Vec<usize> = (0..n).map(|_| 4 + next(12)).collect();
            let row = |k: usize| 30. + 22. * (k as f32 + 0.5);
            let mut links: Vec<Link> = Vec::new();
            for _ in 0..n * 3 / 2 {
                let from = next(n);
                let below = if next(8) == 0 { n } else { (from + 1).min(n) };
                let to = if next(3) == 0 { next(below.min(4)) } else { next(below) };
                let from_off = row(1 + next(rows[from] - 1));
                if !links.iter().any(|l| l.from == from && l.from_off == from_off) {
                    links.push(Link { from, to, from_off, to_off: row(0), net: to });
                }
            }
            let heights: Vec<f32> = rows.iter().map(|&r| 30. + 22. * r as f32).collect();
            let pos = layout(224., &heights, &links);
            let cards: Vec<Rect> = pos.iter().zip(&heights).map(|(p, h)| (p.0, p.1, p.0 + 224., p.1 + h)).collect();
            let edges: Vec<Edge> = links
                .iter()
                .map(|l| Edge {
                    from: l.from,
                    to: l.to,
                    from_y: pos[l.from].1 + l.from_off,
                    to_y: pos[l.to].1 + l.to_off,
                    net: l.net,
                })
                .collect();
            let bad = problems(&cards, &edges, &route(&cards, &edges));
            assert!(bad.is_empty(), "schema {round}: {bad:?}");
        }
    }

    #[test]
    fn stacked_and_overlapping_cards_still_get_a_route() {
        let cards = [(0., 0., 224., 150.), (10., 20., 234., 170.), (100., 60., 324., 210.)];
        let edges = [edge(1, 0, 60., 41.), edge(2, 0, 120., 41.)];
        for r in route(&cards, &edges) {
            assert!(r.len() >= 2 && r.iter().all(|p| p.0.is_finite() && p.1.is_finite()), "{r:?}");
        }
        assert!(route(&cards, &[]).is_empty());
    }
}
