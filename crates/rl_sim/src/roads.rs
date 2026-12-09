//! The road network as a graph, built from the world's road polylines.
//!
//! Roads are traced on a 64 m grid, so two roads that meet share grid points
//! exactly; those points become junctions. Routes are shortest paths by
//! length (Dijkstra with deterministic tie-breaks).

use rl_core::{Fx, V2};
use rl_world::World;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

#[derive(Clone, Debug, Default)]
pub struct RoadNet {
    pub nodes: Vec<V2>,
    /// Neighbours and edge length in metres.
    pub adj: Vec<Vec<(u32, i64)>>,
}

/// A route along the network: node ids, their positions, and the distance
/// along the route to each node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub nodes: Vec<u32>,
    pub path: Vec<V2>,
    pub cum: Vec<Fx>,
}

impl Route {
    pub fn length(&self) -> Fx {
        *self.cum.last().unwrap_or(&Fx::ZERO)
    }

    /// Point and heading at distance `s` along the route. Before the start
    /// the first leg is extended backwards; past the end, the end.
    pub fn at(&self, s: Fx) -> (V2, V2) {
        let n = self.path.len();
        if n < 2 {
            let p = self.path.first().copied().unwrap_or(V2::ZERO);
            return (p, V2::from_int(0, 1));
        }
        if s <= Fx::ZERO {
            let d = (self.path[1] - self.path[0]).norm();
            return (self.path[0] + d.scale(s), d);
        }
        // Binary search for the leg holding s.
        let i = match self.cum.binary_search(&s) {
            Ok(i) => i.min(n - 2),
            Err(i) => (i.max(1) - 1).min(n - 2),
        };
        let (a, b) = (self.path[i], self.path[i + 1]);
        let d = (b - a).norm();
        let along = (s - self.cum[i]).min(self.cum[i + 1] - self.cum[i]);
        (a + d.scale(along), d)
    }
}

impl RoadNet {
    pub fn build(world: &World) -> RoadNet {
        let mut index: BTreeMap<(i64, i64), u32> = BTreeMap::new();
        let mut net = RoadNet::default();
        let mut id = |p: V2, net: &mut RoadNet| -> u32 {
            let key = (p.x.to_num::<i64>(), p.y.to_num::<i64>());
            *index.entry(key).or_insert_with(|| {
                net.nodes.push(p);
                net.adj.push(Vec::new());
                (net.nodes.len() - 1) as u32
            })
        };
        for road in &world.roads {
            for w in road.windows(2) {
                let (a, b) = (id(w[0], &mut net), id(w[1], &mut net));
                if a == b {
                    continue;
                }
                let len = w[0].dist(w[1]).to_num::<i64>().max(1);
                if !net.adj[a as usize].iter().any(|&(n, _)| n == b) {
                    net.adj[a as usize].push((b, len));
                    net.adj[b as usize].push((a, len));
                }
            }
        }
        net
    }

    /// Nearest road node to `p` (lowest id on ties).
    pub fn nearest(&self, p: V2) -> Option<u32> {
        // M9: squared distance in 1/16 m, in integers: no square roots over
        // the tens of thousands of nodes on the 60 km island.
        let sq = |n: &V2| {
            let (dx, dy) = (
                ((n.x - p.x) * Fx::from_num(16)).to_num::<i64>(),
                ((n.y - p.y) * Fx::from_num(16)).to_num::<i64>(),
            );
            dx * dx + dy * dy
        };
        self.nodes
            .iter()
            .enumerate()
            .min_by_key(|(i, n)| (sq(n), *i))
            .map(|(i, _)| i as u32)
    }

    /// Shortest route by road from the node nearest `from` to the node nearest `to`.
    pub fn route(&self, from: V2, to: V2) -> Option<Route> {
        let (s, t) = (self.nearest(from)?, self.nearest(to)?);
        self.route_nodes(s, t, &BTreeMap::new())
    }

    /// M9: shortest route between two nodes, with an extra cost in metres
    /// for entering the nodes in `avoid` (road another column holds).
    pub fn route_nodes(&self, s: u32, t: u32, avoid: &BTreeMap<u32, i64>) -> Option<Route> {
        let n = self.nodes.len();
        let mut dist = vec![i64::MAX; n];
        let mut prev = vec![u32::MAX; n];
        let mut open = BinaryHeap::new();
        dist[s as usize] = 0;
        open.push(Reverse((0i64, s)));
        while let Some(Reverse((d, u))) = open.pop() {
            if d > dist[u as usize] {
                continue;
            }
            if u == t {
                break;
            }
            for &(v, len) in &self.adj[u as usize] {
                let nd = d + len + avoid.get(&v).copied().unwrap_or(0);
                if nd < dist[v as usize] {
                    dist[v as usize] = nd;
                    prev[v as usize] = u;
                    open.push(Reverse((nd, v)));
                }
            }
        }
        if dist[t as usize] == i64::MAX {
            return None;
        }
        let mut nodes = vec![t];
        while *nodes.last().unwrap() != s {
            nodes.push(prev[*nodes.last().unwrap() as usize]);
        }
        nodes.reverse();
        let path: Vec<V2> = nodes.iter().map(|&i| self.nodes[i as usize]).collect();
        let mut cum = vec![Fx::ZERO];
        for w in path.windows(2) {
            cum.push(*cum.last().unwrap() + w[0].dist(w[1]));
        }
        Some(Route { nodes, path, cum })
    }

    /// Length of road in the network, metres.
    pub fn total_m(&self) -> i64 {
        self.adj.iter().flatten().map(|&(_, l)| l).sum::<i64>() / 2
    }
}
