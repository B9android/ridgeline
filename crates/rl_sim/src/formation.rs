//! Formations are shapes made of men.
//!
//! A slot is an offset `(right, forward)` in metres from the battalion centre,
//! in the battalion's own frame. Frontage, depth and density come from the
//! shape; later milestones (fire, shock) read the soldiers' real positions, so
//! the line/column/square trade-offs come from geometry, not from tables.

use rl_core::{Fx, fx, fxi};
use rl_rules::Rules;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Formation {
    Line,
    /// Column of divisions: two companies abreast, the rest behind.
    Column,
    /// Hollow square, four faces outward.
    Square,
}

impl Formation {
    pub fn name(self) -> &'static str {
        match self {
            Formation::Line => "line",
            Formation::Column => "column",
            Formation::Square => "square",
        }
    }
}

/// Time a formation change takes, in seconds, for an army with these rules.
pub fn change_seconds(rules: &Rules, from: Formation, to: Formation) -> i64 {
    match (from, to) {
        (_, Formation::Square) => rules.change_to_square_s,
        (Formation::Square, _) => rules.change_from_square_s,
        _ => rules.change_line_column_s,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotParams {
    pub ranks: u32,
    pub companies: u32,
    pub per_company: u32,
    /// Width of one file, metres.
    pub file_w: Fx,
    /// Distance between ranks, metres.
    pub rank_d: Fx,
    /// Interval between companies in line, metres.
    pub co_gap: Fx,
}

impl SlotParams {
    /// Slot geometry for a battalion of an army with these rules.
    pub fn new(rules: &Rules, companies: u32, per_company: u32) -> SlotParams {
        SlotParams { ranks: rules.ranks, companies, per_company, file_w: rules.file_w, rank_d: rules.rank_d, co_gap: fx(15, 10) }
    }

    fn files_per_company(&self) -> u32 {
        self.per_company.div_ceil(self.ranks)
    }

    fn company_width(&self) -> Fx {
        fxi(self.files_per_company() as i64) * self.file_w
    }

    /// Frontage of the battalion in line, metres.
    pub fn line_frontage(&self) -> Fx {
        let n = self.companies as i64;
        self.company_width() * fxi(n) + self.co_gap * fxi(n - 1)
    }

    /// Half the width and half the depth of the ground the formation covers,
    /// metres, measured from the battalion centre (a little generous: every
    /// slot lies inside it).
    pub fn half_extent(&self, f: Formation) -> (Fx, Fx) {
        let deep = self.rank_d * fxi(self.ranks as i64);
        match f {
            Formation::Line => (self.line_frontage() / fxi(2), deep),
            Formation::Column => {
                let divs = self.companies.div_ceil(2) as i64;
                (self.company_width(), (deep + fxi(4)) * fxi(divs) / fxi(2) + self.rank_d)
            }
            Formation::Square => {
                let per_face = (self.companies * self.per_company).div_ceil(4);
                let side = fxi(per_face.div_ceil(self.ranks) as i64) * self.file_w;
                let h = side / fxi(2) + deep;
                (h, h)
            }
        }
    }

    /// Whether the man in slot `s` can level his musket: the front two ranks of
    /// a line, of the leading division of a column, or of each square face.
    /// Everything else is masked by the men in front.
    pub fn can_fire(&self, f: Formation, s: u32) -> bool {
        match f {
            Formation::Line => (s % self.per_company) % self.ranks < 2,
            Formation::Column => s / self.per_company < 2 && (s % self.per_company) % self.ranks < 2,
            Formation::Square => {
                let per_face = (self.companies * self.per_company).div_ceil(4);
                (s % per_face) % self.ranks < 2
            }
        }
    }

    /// Direction the man in slot `s` faces, as (right, forward) in the
    /// battalion frame. Square faces look outward.
    pub fn slot_facing(&self, f: Formation, s: u32) -> (Fx, Fx) {
        if f != Formation::Square {
            return (fxi(0), fxi(1));
        }
        let per_face = (self.companies * self.per_company).div_ceil(4);
        match s / per_face {
            0 => (fxi(0), fxi(1)),
            1 => (fxi(1), fxi(0)),
            2 => (fxi(0), fxi(-1)),
            _ => (fxi(-1), fxi(0)),
        }
    }

    /// Slot `s` (0-based across the battalion) in formation `f`.
    pub fn slot(&self, f: Formation, s: u32) -> (Fx, Fx) {
        let co = s / self.per_company;
        let k = s % self.per_company;
        let file = (k / self.ranks) as i64;
        let rank = (k % self.ranks) as i64;
        let cw = self.company_width();
        match f {
            Formation::Line => {
                let x0 = -self.line_frontage() / fxi(2);
                let x = x0 + (cw + self.co_gap) * fxi(co as i64) + self.file_w * fxi(file) + self.file_w / fxi(2);
                (x, -self.rank_d * fxi(rank))
            }
            Formation::Column => {
                // Two companies abreast per "division"; divisions 4 m apart behind.
                let div = (co / 2) as i64;
                let half = (co % 2) as i64;
                let x = -cw + cw * fxi(half) + self.file_w * fxi(file) + self.file_w / fxi(2);
                let depth = self.rank_d * fxi(self.ranks as i64) + fxi(4);
                let mid = depth * fxi((self.companies as i64 / 2 - 1).max(0)) / fxi(2);
                (x, mid - depth * fxi(div) - self.rank_d * fxi(rank))
            }
            Formation::Square => {
                // Men divided into four faces; each face's front rank faces out.
                let n = self.companies * self.per_company;
                let per_face = n.div_ceil(4);
                let face = s / per_face;
                let i = s % per_face;
                let files = per_face.div_ceil(self.ranks) as i64;
                let file = (i / self.ranks) as i64;
                let rank = (i % self.ranks) as i64;
                let side = fxi(files) * self.file_w;
                let half = side / fxi(2) + self.rank_d * fxi(self.ranks as i64);
                let along = -side / fxi(2) + self.file_w * fxi(file) + self.file_w / fxi(2);
                let out = half - self.rank_d * fxi(rank);
                match face {
                    0 => (along, out),  // front
                    1 => (out, -along), // right
                    2 => (-along, -out), // rear
                    _ => (-out, along), // left
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_rank() -> SlotParams {
        SlotParams::new(&Rules::baseline(), 6, 100)
    }

    #[test]
    fn french_battalion_frontage_is_plausible() {
        // 600 men in three ranks: ~120 m of front plus intervals.
        let p = three_rank();
        let w: f64 = p.line_frontage().to_num();
        assert!((110.0..140.0).contains(&w), "frontage {w}");
    }

    #[test]
    fn two_ranks_are_wider_than_three() {
        let mut r = Rules::baseline();
        r.ranks = 2;
        assert!(SlotParams::new(&r, 6, 100).line_frontage() > three_rank().line_frontage());
    }

    #[test]
    fn column_is_deeper_than_it_is_wide_per_man() {
        let p = three_rank();
        let n = p.companies * p.per_company;
        let (mut minx, mut maxx, mut miny, mut maxy) = (fxi(1000), fxi(-1000), fxi(1000), fxi(-1000));
        for s in 0..n {
            let (x, y) = p.slot(Formation::Column, s);
            minx = minx.min(x);
            maxx = maxx.max(x);
            miny = miny.min(y);
            maxy = maxy.max(y);
        }
        assert!(maxx - minx < p.line_frontage() / fxi(2));
        assert!(maxy - miny > fxi(15));
    }

    #[test]
    fn slots_are_distinct() {
        let p = three_rank();
        for f in [Formation::Line, Formation::Column, Formation::Square] {
            let mut v: Vec<(i64, i64)> =
                (0..600).map(|s| p.slot(f, s)).map(|(x, y)| ((x * fxi(100)).to_num(), (y * fxi(100)).to_num())).collect();
            v.sort();
            v.dedup();
            assert_eq!(v.len(), 600, "{f:?} has overlapping slots");
        }
    }
}
