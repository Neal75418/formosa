//! 並排進路口：轉完會到同一線的，或旁邊有公車、又有人要轉彎的（公車長，車頭車尾會掃進隔壁那一線），
//! 一台走完再換下一台

use bevy::prelude::*;

use super::npc_ahead::Track;
use super::npc_control::Limit;
use super::npc_obstacles::STOP_AIM_BEFORE_LINE;
use crate::world::{LaneNetwork, Turn};

/// 正要開進路口、或在路口裡的 NPC 車
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Entering {
    pub car: Entity,
    /// 從哪一條車道段開進來
    pub from: usize,
    /// 開到哪一條車道段
    pub to: usize,
    /// 車身中心過了那條車道段的盡頭多遠（公尺）；還沒到是負的
    pub progress: f32,
    /// 不是直行
    pub turning: bool,
    pub bus: bool,
    pub half_length: f32,
    pub speed: f32,
}

/// 沿 track 開、車身中心在世界座標 pos 的車，走哪一條連接線過前面的路口：（連接線, 過了車道段的盡頭多遠）。
/// 前面沒有路口，或已經開出來了，是 None
pub(super) fn entering(
    track: &Track,
    lanes: &LaneNetwork,
    wish: impl Fn(usize) -> Option<Turn>,
    pos: Vec2,
) -> Option<(usize, f32)> {
    let (from, link) = match track {
        Track::Strip(i) | Track::Change { to: i, .. } => (*i, lanes.next_link(*i, wish(*i))?),
        Track::Link(link) => (lanes.links[*link].from, *link),
    };
    let progress = match track {
        Track::Link(link) => lanes.links[*link].path.project(pos).0,
        _ => lanes.strips[from].path.project(pos).0 - lanes.strips[from].path.length(),
    };
    Some((link, progress))
}

/// me 要讓隔壁的 other 先走時的限制：還沒進路口就在停止線前等它的車尾離開 gap 公尺以上，
/// 進了路口就跟在它後面。誰先：開得比較前面的；一樣前面就照 `Entity` 排序
pub(super) fn after_you(
    me: &Entering,
    other: &Entering,
    lanes: &LaneNetwork,
    gap: f32,
    reaction: f32,
) -> Option<Limit> {
    let beside = me.from != other.from && lanes.abreast(me.from).any(|i| i == other.from);
    let sweeps = (me.bus || other.bus) && (me.turning || other.turning);
    let meet = sweeps || me.to == other.to;
    let lead = other.progress - me.progress;
    let behind = lead > 0.0 || (lead == 0.0 && other.car < me.car);
    if !beside || !meet || !behind {
        return None;
    }
    let clear = lead - me.half_length - other.half_length;
    if me.progress >= 0.0 {
        return Some(Limit {
            distance: clear - gap,
            speed: other.speed * (clear / gap).clamp(0.0, 1.0),
            reaction,
        });
    }
    (clear < gap).then_some(Limit {
        distance: -me.progress - me.half_length - STOP_AIM_BEFORE_LINE,
        speed: 0.0,
        reaction: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ximending_layout;

    #[test]
    fn how_far_a_car_has_entered_is_measured_from_the_end_of_its_lane() {
        let layout = ximending_layout();
        let lanes = &layout.lanes;
        for (link, l) in lanes.links.iter().enumerate().filter(|(_, l)| l.marked) {
            let strip = &lanes.strips[l.from].path;
            let change = Track::Change {
                to: l.from,
                path: strip.clone(),
            };
            let (before, inside) = (strip.at(strip.length() - 5.0).pos, l.path.at(1.0).pos);
            for (track, pos, expected) in [
                (Track::Strip(l.from), before, -5.0),
                (change, before, -5.0),
                (Track::Link(link), inside, 1.0),
            ] {
                let (_, progress) = entering(&track, lanes, |_| Some(l.turn), pos).unwrap();
                assert!((progress - expected).abs() < 0.01, "{link}：{progress}");
            }
        }
        // 前面沒有路口
        let open_end = lanes.strips.iter().position(|s| s.junction.is_none());
        let track = Track::Strip(open_end.unwrap());
        assert_eq!(entering(&track, lanes, |_| None, Vec2::ZERO), None);
    }

    #[test]
    fn only_the_one_behind_waits_and_only_when_the_two_would_meet() {
        let lanes = ximending_layout().lanes;
        let (left, right) = (0..lanes.strips.len())
            .find_map(|i| Some((i, lanes.strips[i].right?)))
            .unwrap();
        let elsewhere = (0..lanes.strips.len())
            .find(|&i| !lanes.abreast(left).any(|j| j == i))
            .unwrap();
        let mut world = World::new();
        let mut cars = [world.spawn_empty().id(), world.spawn_empty().id()];
        cars.sort();
        let bus = Entering {
            car: cars[0],
            from: left,
            to: left,
            progress: -5.0,
            turning: true,
            bus: true,
            half_length: 4.0,
            speed: 3.0,
        };
        let car = Entering {
            car: cars[1],
            from: right,
            to: right,
            progress: -3.0,
            bus: false,
            half_length: 2.0,
            ..bus
        };
        let limit = |me: &Entering, other: &Entering| after_you(me, other, &lanes, 2.0, 1.0);
        // 汽車在前面：公車停在線前 1 m 等，汽車不用等
        let wait = limit(&bus, &car).unwrap();
        assert_eq!((wait.distance, wait.speed), (0.0, 0.0));
        assert_eq!(limit(&car, &bus), None);
        // 一樣前面：排序前面的先
        let level = Entering {
            progress: -5.0,
            ..car
        };
        assert!(limit(&level, &bus).is_some() && limit(&bus, &level).is_none());
        // 汽車的車尾離公車車頭 2 m 以上（中心差 8 m）就不用等
        let at = |progress: f32| Entering { progress, ..car };
        assert!(limit(&bus, &at(2.9)).is_some() && limit(&bus, &at(3.1)).is_none());
        // 都進了路口：跟在後面，貼上時停著
        let inside = |progress: f32| Entering { progress, ..bus };
        let follow = limit(&inside(1.0), &at(12.0)).unwrap();
        assert_eq!((follow.distance, follow.speed), (3.0, 3.0));
        assert_eq!(limit(&inside(1.0), &at(7.0)).unwrap().speed, 0.0);
        // 同一線的前後兩台：由跟車管
        assert_eq!(limit(&bus, &Entering { from: left, ..car }), None);
        // 都直行、都不是公車、不在隔壁：各走各的
        let straight = |e: &Entering| Entering {
            turning: false,
            ..*e
        };
        assert_eq!(limit(&straight(&bus), &straight(&car)), None);
        assert!(limit(&bus, &straight(&car)).is_some());
        // 兩台都是汽車：轉完到同一線的才要排
        let small = Entering { bus: false, ..bus };
        assert_eq!(limit(&small, &car), None);
        assert!(limit(&small, &Entering { to: left, ..car }).is_some());
        assert_eq!(
            limit(
                &bus,
                &Entering {
                    from: elsewhere,
                    ..car
                }
            ),
            None
        );
    }
}
