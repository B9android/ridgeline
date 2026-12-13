//! Routes round water. A battalion ordered across a lake or a river too
//! deep to wade goes round it, or over a bridge or a ford, instead of
//! marching straight in.
//!
//! When a unit's destination changes, [`Sim::plan_route`] checks the
//! straight line. If it is dry (the usual case), nothing changes: the unit
//! marches straight there as before. If it crosses deep water, an A* search
//! over the world's grid finds a way round; the route is kept on the unit as
//! waypoints (`Battalion::path`), straightened where the ground allows, and
//! the unit marches from one to the next. Cells next to deep water are kept
//! clear so the whole body of men stays dry, except at bridges and fords,
//! where the men file across.
//!
//! As a last guard the battalion step never moves a unit's centre from dry
//! ground into deep water, and the soldier step never sends a man to a place
//! in his formation that is under water: he closes on the centre line
//! instead (a column files over a bridge).
//!
//! Integer maths and a deterministic search order, so a replay finds the
//! same route.

use crate::Sim;
use rl_core::{Fx, V2, fx, fxi};
use rl_world::{Ground, World};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Water no formed body of men can wade: sea, lake, or a river too deep to
/// ford (the world's going there is 20% or less). Bridges and fords are not.
pub fn deep_water(world: &World, p: V2) -> bool {
    let (deep, road) = world.deep_water_cell(p);
    // Bridges carry roads: only a road cell can be a deck.
    deep && (!road || !on_bridge(world, p))
}

/// On a bridge's deck (some decks are drawn over cells the grid calls river).
fn on_bridge(world: &World, p: V2) -> bool {
    world.bridges.iter().any(|b| {
        let at = V2::from_int(b.x as i64, b.y as i64);
        let d = p - at;
        if d.x.abs() > fxi(80) || d.y.abs() > fxi(80) {
            return false;
        }
        let along = V2::new(fx(b.dx as i64, 1024), fx(b.dy as i64, 1024));
        let (a, c) = (d.dot(along), d.dot(along.perp()));
        a.abs() <= fxi(b.len_m as i64 / 2 + 4) && c.abs() <= fxi(b.width_m as i64 / 2 + 4)
    })
}

/// A crossing point: a bridge or a ford, where men may stand next to deep
/// water.
fn crossing(world: &World, p: V2) -> bool {
    matches!(world.ground_at(p), Ground::Bridge | Ground::Ford) || on_bridge(world, p)
}

/// Whether the straight line from `a` to `b` touches deep water (every 4 m).
pub fn wet_line(world: &World, a: V2, b: V2) -> bool {
    let len: i64 = a.dist(b).to_num();
    (0..=len / 4).any(|i| deep_water(world, a + (b - a).scale(fx(i * 4, len.max(1)))))
}

/// Whether any deep water lies within `r` metres (a square) of `p`, on the
/// world's 16 m grid.
pub fn water_within(world: &World, p: V2, r: i64) -> bool {
    let n = r / 16 + 1;
    (-n..=n).any(|j| (-n..=n).any(|i| deep_water(world, p + V2::from_int(i * 16, j * 16))))
}

/// Search grid cell, metres.
const CELL_M: i64 = 16;
/// How far beyond the start and goal the search may roam, metres.
const MARGIN_M: i64 = 1600;
/// A new destination this close to the old one keeps the old route.
const REPLAN_M: i64 = 50;
/// Longest straight march planned round water, metres.
const MAX_ROUTE_M: i64 = 3000;
/// Cells kept clear of deep water either side of a route.
const CLEAR_CELLS: i64 = 2;
/// Most cells a search may open (a 5 km box is about 100,000 cells).
const MAX_OPEN: usize = 400_000;

/// A route from `from` to `to` round deep water: waypoints, the last being
/// `to` (or the nearest reachable dry point to it). Empty if the straight
/// line is dry.
pub fn route(world: &World, from: V2, to: V2) -> Vec<V2> {
    if !wet_line(world, from, to) {
        return Vec::new();
    }
    let size = world.size_m();
    let (fx_, fy_) = (from.x.to_num::<i64>(), from.y.to_num::<i64>());
    let (tx, ty) = (to.x.to_num::<i64>(), to.y.to_num::<i64>());
    let x0 = (fx_.min(tx) - MARGIN_M).max(0) / CELL_M;
    let y0 = (fy_.min(ty) - MARGIN_M).max(0) / CELL_M;
    let x1 = (fx_.max(tx) + MARGIN_M).min(size) / CELL_M;
    let y1 = (fy_.max(ty) + MARGIN_M).min(size) / CELL_M;
    let (w, h) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    // Cells centred on the world's own samples, so a cell is the ground the
    // world says is there.
    let centre = |i: usize, j: usize| V2::from_int((x0 + i as i64) * CELL_M, (y0 + j as i64) * CELL_M);
    // Passable cells: dry, and not beside deep water unless a crossing.
    let wet: Vec<bool> = (0..w * h).map(|k| deep_water(world, centre(k % w, k / w))).collect();
    let cross: Vec<bool> = (0..w * h).map(|k| !wet[k] && crossing(world, centre(k % w, k / w))).collect();
    // Any of `v` within `r` cells of cell `k`.
    let near = |v: &[bool], k: usize, r: i64| {
        let (i, j) = ((k % w) as i64, (k / w) as i64);
        (-r..=r).any(|dj| {
            (-r..=r).any(|di| {
                let (a, b) = (i + di, j + dj);
                a >= 0 && b >= 0 && a < w as i64 && b < h as i64 && v[b as usize * w + a as usize]
            })
        })
    };
    // Keep 32 m from deep water, so a column's flanks stay dry; within
    // 48 m of a bridge or ford the way may run to the water's edge.
    let open: Vec<bool> = (0..w * h).map(|k| !wet[k] && (near(&cross, k, 3) || !near(&wet, k, CLEAR_CELLS))).collect();
    let cell = |p: V2| -> Option<usize> {
        let i = (p.x.to_num::<i64>() + CELL_M / 2) / CELL_M - x0;
        let j = (p.y.to_num::<i64>() + CELL_M / 2) / CELL_M - y0;
        (i >= 0 && j >= 0 && (i as usize) < w && (j as usize) < h).then(|| j as usize * w + i as usize)
    };
    let (Some(start), Some(goal)) = (cell(from), cell(to)) else { return Vec::new() };
    // Octile heuristic, 10 per straight step and 14 per diagonal.
    let hfn = |k: usize| -> u32 {
        let (dx, dy) = (((k % w) as i64 - (goal % w) as i64).unsigned_abs(), ((k / w) as i64 - (goal / w) as i64).unsigned_abs());
        (10 * dx.max(dy) + 4 * dx.min(dy)) as u32
    };
    let mut g = vec![u32::MAX; w * h];
    let mut came = vec![u32::MAX; w * h];
    let mut heap = BinaryHeap::new();
    g[start] = 0;
    heap.push(Reverse((hfn(start), start)));
    let mut best = (hfn(start), start);
    let mut opened = 0;
    while let Some(Reverse((_, k))) = heap.pop() {
        if k == goal {
            best = (0, k);
            break;
        }
        opened += 1;
        if opened > MAX_OPEN {
            break;
        }
        let (i, j) = ((k % w) as i64, (k / w) as i64);
        for (di, dj, cost) in [(1, 0, 10), (-1, 0, 10), (0, 1, 10), (0, -1, 10), (1, 1, 14), (1, -1, 14), (-1, 1, 14), (-1, -1, 14)] {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= w as i64 || b >= h as i64 {
                continue;
            }
            let n = b as usize * w + a as usize;
            // The start cell may be beside the water; every other must be open.
            if !open[n] && n != goal {
                continue;
            }
            // No cutting a corner past water.
            if di != 0 && dj != 0 && (!open[j as usize * w + a as usize] || !open[b as usize * w + i as usize]) {
                continue;
            }
            let ng = g[k].saturating_add(cost);
            if ng < g[n] {
                g[n] = ng;
                came[n] = k as u32;
                let hn = hfn(n);
                if hn < best.0 {
                    best = (hn, n);
                }
                heap.push(Reverse((ng + hn, n)));
            }
        }
    }
    let end = best.1;
    let mut cells = vec![end];
    while let Some(&k) = cells.last() {
        let p = came[k];
        if p == u32::MAX {
            break;
        }
        cells.push(p as usize);
    }
    cells.reverse();
    let at_cell = |k: usize| centre(k % w, k / w);
    // Points the route must keep: 40 m before and after each crossing, along
    // it, so a column lines up on a bridge before it and is clear of the
    // water before it turns.
    let mut must: Vec<(usize, V2)> = Vec::new();
    let mut s = 0;
    while s < cells.len() {
        if !cross[cells[s]] {
            s += 1;
            continue;
        }
        let mut e = s;
        while e + 1 < cells.len() && cross[cells[e + 1]] {
            e += 1;
        }
        let (a, b) = (at_cell(cells[s.saturating_sub(1)]), at_cell(cells[(e + 1).min(cells.len() - 1)]));
        let dir = (b - a).norm();
        if dir != V2::ZERO {
            let entry = at_cell(cells[s]) - dir.scale(fxi(40));
            let exit = at_cell(cells[e]) + dir.scale(fxi(40));
            if !deep_water(world, entry) {
                must.push((s, entry));
            }
            must.push((s, at_cell(cells[s])));
            must.push((e, at_cell(cells[e])));
            if !deep_water(world, exit) {
                must.push((e, exit));
            }
        }
        s = e + 1;
    }
    let last = cells.len() - 1;
    must.push((last, at_cell(cells[last])));
    // Straighten between the kept points: from each point, jump to the
    // furthest cell the straight line reaches over open cells only.
    let line_open = |a: V2, b: V2| {
        let len: i64 = a.dist(b).to_num();
        (0..=len / 4).all(|s| cell(a + (b - a).scale(fx(s * 4, len.max(1)))).is_some_and(|c| open[c] || cross[c] || c == goal))
    };
    let mut out: Vec<V2> = Vec::new();
    let mut at = from;
    let mut i = 0;
    for (m, point) in must {
        while i < m && !line_open(at, point) {
            let mut j = m;
            while j > i + 1 && !line_open(at, at_cell(cells[j])) {
                j -= 1;
            }
            at = at_cell(cells[j]);
            out.push(at);
            i = j;
        }
        if out.last() != Some(&point) {
            out.push(point);
        }
        at = point;
        i = i.max(m);
    }
    // End on the goal itself when it was reached.
    if end == goal {
        out.pop();
        out.push(to);
    }
    out
}

impl Sim {
    /// Re-plan a unit's route if its destination has changed since the
    /// last plan (called from the battalion step).
    pub(crate) fn plan_route(&mut self, i: usize) {
        let b = &self.bns[i];
        // Aggregates and columns on the road are planned once they are men
        // on the field again.
        if b.dest == b.path_for || b.aggregated || b.road.is_some() {
            return;
        }
        // An order to much the same place keeps the route it has (officers
        // re-issue their orders every few seconds, and a running unit's
        // flight moves on every tick).
        if let (Some(d), Some(f)) = (b.dest, b.path_for)
            && d.dist(f) < fxi(REPLAN_M)
        {
            self.bns[i].path_for = Some(d);
            return;
        }
        let path = match b.dest {
            // A charge rides straight at its target; columns on the road
            // and units far from the enemy (aggregates) follow the roads;
            // a march of many kilometres is for the road too.
            Some(d) if b.charge.is_none() && b.morale != crate::Morale::Routing && b.pos.dist(d) < fxi(MAX_ROUTE_M) => {
                route(&self.world, b.pos, d)
            }
            _ => Vec::new(),
        };
        let b = &mut self.bns[i];
        b.path_for = b.dest;
        // The last waypoint is the destination itself (or the nearest point
        // to it the unit can reach).
        if let Some(&last) = path.last() {
            b.dest = Some(last);
            b.path_for = b.dest;
        }
        b.path = path;
        if !b.path.is_empty() {
            b.path.pop();
        }
    }
}

/// How close a unit must come to a waypoint before heading for the next.
pub(crate) fn waypoint_m() -> Fx {
    fxi(6)
}
