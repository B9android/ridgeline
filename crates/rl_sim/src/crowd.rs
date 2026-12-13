//! Friendly units give way to one another instead of marching through.
//!
//! Every formed unit on the field covers a box of ground (its formation's
//! half width and half depth about its centre, turned to its facing). A unit
//! on the march looks a short way ahead; if its own box would run into a
//! friend's, it takes the oblique step, as drilled troops did: it keeps its
//! front toward the destination and edges half-left or half-right until the
//! way is clear, or sidesteps outright if it is already crowding the friend.
//! Head-on, both keep to their right. If the friend is halted on the very
//! ground the unit was sent to, it halts short instead of circling.
//!
//! Enemies are not obstacles here (contact with them is combat), and nor are
//! charges, routing units, road columns or aggregates.

use crate::{Battalion, Morale, Side};
use rl_core::{Fx, V2, ZERO, fx, fxi};

/// Ticks a unit works round friends before it presses on through them.
pub(crate) const JAM_TICKS: u32 = 60 * crate::TICKS_PER_SEC as u32;

/// Space kept between two units' boxes, metres.
fn gap() -> Fx {
    fxi(3)
}

/// How far ahead a marching unit looks for friends in its way, metres.
fn probe() -> Fx {
    fxi(20)
}

/// The ground one unit covers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Foot {
    pos: V2,
    facing: V2,
    w: Fx,
    d: Fx,
    side: Side,
    moving: bool,
}

/// What the marching unit does this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Way {
    /// The way is clear: march straight on.
    Ahead,
    /// Step in this direction (a unit vector) with the front kept as it is.
    Step(V2),
    /// Boxed in: stand this tick.
    Hold,
    /// A halted friend stands on the destination: halt here.
    Halt,
}

/// The boxes of every unit that can be in another's way.
pub(crate) fn feet(bns: &[Battalion]) -> Vec<Option<Foot>> {
    bns.iter()
        .map(|b| {
            (!b.aggregated && b.road.is_none() && b.alive > 0).then(|| {
                let (w, d) = b.slots.half_extent(b.formation);
                Foot { pos: b.pos, facing: b.facing, w, d, side: b.side, moving: b.dest.is_some() }
            })
        })
        .collect()
}

/// Whether unit `b` steers round friends at all.
pub(crate) fn gives_way(b: &Battalion) -> bool {
    !b.aggregated && b.road.is_none() && b.charge.is_none() && b.morale != Morale::Routing
}

fn right_of(f: V2) -> V2 {
    V2::new(f.y, -f.x)
}

/// How far a box of half size (`w`, `d`) at `at`, fronted along `ax`, runs
/// into `o`'s box plus the gap, in metres (positive: they overlap). The
/// friend's box is measured along our own axes, which is a little generous
/// when the two stand at an angle.
fn overlap(at: V2, ax: V2, w: Fx, d: Fx, o: &Foot) -> Fx {
    let right = right_of(ax);
    let ofr = right_of(o.facing);
    let el = o.w * right.dot(ofr).abs() + o.d * right.dot(o.facing).abs();
    let ea = o.w * ax.dot(ofr).abs() + o.d * ax.dot(o.facing).abs();
    let rel = o.pos - at;
    let lat = w + el + gap() - rel.dot(right).abs();
    let along = d + ea + gap() - rel.dot(ax).abs();
    lat.min(along)
}

/// How unit `me` at `pos`, fronted along `ax` with half size (`w`, `d`) and
/// marching for `dest`, gets past its friends this tick.
#[allow(clippy::too_many_arguments)]
/// `wet` says where the unit may not step (deep water).
pub(crate) fn give_way(feet: &[Option<Foot>], me: usize, side: Side, pos: V2, ax: V2, w: Fx, d: Fx, dest: V2, wet: impl Fn(V2) -> bool) -> Way {
    // Beyond this no friend's box (the widest is a line, ~70 m each side of
    // its centre) can reach ours within the probe.
    let reach = w.max(d) + probe() * fxi(2) + fxi(100);
    let near = || {
        feet.iter()
            .enumerate()
            .filter(move |&(j, f)| j != me && f.is_some_and(|f| f.side == side && (f.pos.x - pos.x).abs() < reach && (f.pos.y - pos.y).abs() < reach))
            .filter_map(|(_, f)| f.as_ref())
    };
    let worst = |at: V2| near().map(|o| overlap(at, ax, w, d, o)).fold(fxi(-1_000_000), Fx::max);
    let left = pos.dist(dest);
    let look = probe().min(left);
    let ahead = pos + ax.scale(look);
    if worst(ahead) <= ZERO {
        return Way::Ahead;
    }
    let near: Vec<&Foot> = near().collect();
    // The friend most in the way, and which side of us it stands.
    let o = near.iter().max_by_key(|o| overlap(ahead, ax, w, d, o)).expect("near is not empty");
    // A friend on the destination itself: halt short of it, if it is halted
    // there or we are nearly there.
    if overlap(dest, ax, w, d, o) > ZERO && (!o.moving || left < probe() * fxi(2)) {
        return Way::Halt;
    }
    let right = right_of(ax);
    let lat = (o.pos - pos).dot(right);
    // Away from the friend; dead ahead, keep to the right.
    let away = if lat > fx(5, 10) { -right } else { right };
    let now = worst(pos);
    let half = fx(7071, 10000);
    for dir in [(ax.scale(half) + away.scale(half)), away, (ax.scale(half) - away.scale(half)), -away] {
        let probe_at = pos + dir.scale(probe());
        if wet(pos + dir.scale(fxi(8))) || wet(probe_at) {
            continue;
        }
        let o = worst(probe_at);
        if o <= ZERO || o < now - fx(1, 10) {
            return Way::Step(dir);
        }
    }
    Way::Hold
}

#[cfg(test)]
mod tests {
    use super::*;

    fn foot(x: i64, y: i64, fy: i64, moving: bool) -> Option<Foot> {
        Some(Foot { pos: V2::from_int(x, y), facing: V2::from_int(0, fy), w: fxi(20), d: fxi(12), side: Side::French, moving })
    }

    #[test]
    fn a_clear_road_is_marched_straight() {
        let feet = vec![foot(0, 0, 1, true), foot(200, 0, 1, false)];
        let w = give_way(&feet, 0, Side::French, V2::from_int(0, 0), V2::from_int(0, 1), fxi(20), fxi(12), V2::from_int(0, 300), |_| false);
        assert_eq!(w, Way::Ahead);
    }

    #[test]
    fn head_on_both_keep_right() {
        let feet = vec![foot(0, 0, 1, true), foot(0, 40, -1, true)];
        let a = give_way(&feet, 0, Side::French, V2::from_int(0, 0), V2::from_int(0, 1), fxi(20), fxi(12), V2::from_int(0, 300), |_| false);
        let b = give_way(&feet, 1, Side::French, V2::from_int(0, 40), V2::from_int(0, -1), fxi(20), fxi(12), V2::from_int(0, -300), |_| false);
        let (Way::Step(da), Way::Step(db)) = (a, b) else { panic!("{a:?} {b:?}") };
        assert!(da.x > ZERO && db.x < ZERO, "a steps {da:?}, b steps {db:?}: they must pass right shoulder to right shoulder");
    }

    #[test]
    fn a_halted_friend_on_the_destination_halts_us_short() {
        let feet = vec![foot(0, 0, 1, true), foot(0, 40, 1, false)];
        let w = give_way(&feet, 0, Side::French, V2::from_int(0, 0), V2::from_int(0, 1), fxi(20), fxi(12), V2::from_int(0, 40), |_| false);
        assert_eq!(w, Way::Halt);
    }

    #[test]
    fn enemies_are_not_obstacles() {
        let mut feet = vec![foot(0, 0, 1, true), foot(0, 30, -1, false)];
        if let Some(f) = feet[1].as_mut() {
            f.side = Side::Allied;
        }
        let w = give_way(&feet, 0, Side::French, V2::from_int(0, 0), V2::from_int(0, 1), fxi(20), fxi(12), V2::from_int(0, 300), |_| false);
        assert_eq!(w, Way::Ahead);
    }
}
