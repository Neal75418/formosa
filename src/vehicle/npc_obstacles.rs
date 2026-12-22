//! NPC 車看前車與障礙：路上的東西都當成平面上的長方形，沿自己接下來要開的路，
//! 看車身開到哪裡會碰到，換車道前也用同一套看旁邊有沒有空間

use bevy::prelude::*;

use super::npc_ahead::Ahead;
use super::npc_control::{COMFORT_ACCEL, COMFORT_BRAKE};
use super::npc_stuck::STANDSTILL;
use super::VehicleType;
use crate::world::{LaneNetwork, LanePath, LaneStrip, PathPoint, STOP_LINE_SETBACK};

/// 車身兩側各多留多少才算不會碰到（公尺）
const SIDE_MARGIN: f32 = 0.15;

/// 沿路每隔多遠看一次車身會不會碰到（公尺），碰到了再往回縮小範圍
const STEP: f32 = 0.5;

/// 換到一半的車在這條車道後面多近就不換（公尺）
const REAR_GAP: f32 = 3.0;

/// 後面的車比我快時，再多留它追上來的時間（秒）
const REAR_TIME: f32 = 2.0;

/// 換車道途中，車身最多可以超出這塊車行道的邊多遠（公尺）：車頭車尾會往外甩一點
const EDGE_OVERHANG: f32 = 0.3;

/// 停止線前要留多遠（公尺）：停車瞄準的地方，也是換車道最晚要換完的地方
pub(super) const STOP_AIM_BEFORE_LINE: f32 = 1.0;

/// 換車道的橫移半徑由大到小試（公尺）
const CHANGE_RADII: [f32; 6] = [20.0, 15.0, 10.0, 5.0, 3.0, 2.0];

/// 停在不是 NPC 車的東西（人、玩家的車、停著的車、路障）前面多遠（公尺）：留得出轉到隔壁車道繞過去的空間，
/// 公車長，轉出去時車尾會往外甩，要留得多
pub(super) fn obstacle_gap(vehicle_type: VehicleType) -> f32 {
    match vehicle_type {
        VehicleType::Bus => 7.5,
        VehicleType::Car | VehicleType::Taxi | VehicleType::Scooter => 3.0,
    }
}

/// 路上的一個東西：平面上的長方形（x 是世界 X、y 是世界 Z）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Body {
    pub pos: Vec2,
    /// 車頭方向（單位向量）
    pub heading: Vec2,
    /// x 是寬的一半、y 是長的一半
    pub half: Vec2,
    pub velocity: Vec2,
}

impl Body {
    /// 寬、長的一半是 half 的車身開到 on 那一點時佔的地方
    fn at(on: PathPoint, half: Vec2) -> Self {
        Self {
            pos: on.pos,
            heading: on.heading,
            half,
            velocity: Vec2::ZERO,
        }
    }

    /// 照現在的車速走 time 秒之後
    fn moved(&self, time: f32) -> Self {
        Self {
            pos: self.pos + self.velocity * time,
            ..*self
        }
    }

    /// 照現在的車速走 time 秒，從頭到尾經過的地方
    fn swept(&self, time: f32) -> Self {
        let heading = self.velocity.normalize_or(self.heading);
        let gone = self.velocity * time / 2.0;
        Self {
            pos: self.pos + gone,
            heading,
            half: Vec2::new(
                self.extent(heading.perp()),
                self.extent(heading) + gone.length(),
            ),
            velocity: Vec2::ZERO,
        }
    }

    /// 四個角的位置
    #[cfg(test)]
    pub fn corners(&self) -> [Vec2; 4] {
        let (along, across) = (
            self.heading * self.half.y,
            self.heading.perp() * self.half.x,
        );
        [
            self.pos + along + across,
            self.pos + along - across,
            self.pos - along + across,
            self.pos - along - across,
        ]
    }

    /// 兩個長方形有沒有重疊
    pub fn overlaps(&self, other: &Self) -> bool {
        let offset = other.pos - self.pos;
        let reach = self.half.length() + other.half.length();
        if offset.length_squared() > reach * reach {
            return false;
        }
        // 四條邊的方向上都分不開，就是重疊
        [
            self.heading,
            self.heading.perp(),
            other.heading,
            other.heading.perp(),
        ]
        .iter()
        .all(|&axis| offset.dot(axis).abs() < self.extent(axis) + other.extent(axis))
    }

    /// 長方形在 axis（單位向量）方向上從中心伸出多遠
    pub fn extent(&self, axis: Vec2) -> f32 {
        self.half.y * self.heading.dot(axis).abs() + self.half.x * self.heading.perp_dot(axis).abs()
    }
}

/// 前面擋著的東西
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Contact {
    /// 車身中心再走多遠就會碰到
    pub distance: f32,
    /// 它沿路往前的車速；朝我開來的是 0
    pub speed: f32,
}

/// 沿 ahead 開 sight 公尺以內，寬、長的一半是 half 的車身第一次碰到 other 的地方。
/// 在旁邊、後面動著的不算，由它自己讓；停著的不管在哪裡都算，除非現在就貼著我（那樣我永遠開不走）
pub(super) fn contact(ahead: &Ahead, half: Vec2, sight: f32, other: &Body) -> Option<Contact> {
    let here = ahead.at(0.0);
    let reach = sight + half.length() + other.half.length();
    if here.pos.distance_squared(other.pos) > reach * reach {
        return None;
    }
    let half = half + Vec2::X * SIDE_MARGIN;
    let hits = |distance: f32| Body::at(ahead.at(distance), half).overlaps(other);
    let in_front = (other.pos - here.pos).dot(here.heading) > 0.0;
    let still = other.velocity.length() < STANDSTILL;
    if !in_front && (!still || hits(0.0)) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = (sight / STEP).ceil().max(0.0) as u16;
    let first = (0..=steps)
        .map(|k| f32::from(k) * STEP)
        .find(|&d| hits(d))?;
    // 上一次還沒碰到、這一次碰到了：對半找到 3 cm 以內
    let (mut clear, mut hit) = ((first - STEP).max(0.0), first);
    while hit - clear > 0.03 {
        let middle = f32::midpoint(clear, hit);
        if hits(middle) {
            hit = middle;
        } else {
            clear = middle;
        }
    }
    Some(Contact {
        distance: clear,
        speed: other.velocity.dot(ahead.at(first).heading).max(0.0),
    })
}

/// 想換車道的車
#[derive(Debug, Clone, Copy)]
pub(super) struct Mover {
    /// 參考線上的位置
    pub from: PathPoint,
    /// 車身的寬、長的一半
    pub half: Vec2,
    pub speed: f32,
    /// 橫移的半徑最小多少：再小要先減速才轉得過去
    pub tightest: f32,
    /// 從 from 往前這麼遠以內，新的車道都要是空的（公尺）；繞過障礙要空到超過它
    pub clear_to: f32,
    /// 換完之後還要留多長，給接著要換的下一線用（公尺）
    pub reserve: f32,
}

/// 換到第 to 條車道段的橫移。半徑由大到小試，取第一條「換完時離停止線還有距離、車身留在車行道上、
/// 沿路不碰到 others、後面的車來得及反應」的；都不行是 None
pub(super) fn plan_change(
    lanes: &LaneNetwork,
    to: usize,
    mover: &Mover,
    others: &[Body],
) -> Option<LanePath> {
    let Mover {
        from, half, speed, ..
    } = *mover;
    let lane = &lanes.strips[to];
    let (along, lateral) = lane.path.project(from.pos);
    let across = lateral.abs();
    let room = room_ahead(lane, along, half.y) - mover.reserve;
    if others
        .iter()
        .any(|other| closing_in(&lane.path, along, half.y, speed, other))
    {
        return None;
    }
    let braking = speed * speed / (2.0 * COMFORT_BRAKE);
    let comfortable = [mover.tightest.max(CHANGE_RADII[0])];
    // 繞過去是從停著起步，要好幾秒，這段時間旁邊的車隨時可能停下來。要換過去的那一線上的不用
    // 這樣算：前面的我會跟著它，後面的 closing_in 看過了
    let (passing, stopping): (Vec<&Body>, Vec<&Body>) = others
        .iter()
        .partition(|other| mover.clear_to <= 0.0 || in_lane(&lane.path, other).is_some());
    comfortable
        .into_iter()
        .chain(CHANGE_RADII)
        // 橫移超過半徑的兩倍，車身會轉過頭、往回開
        .filter(|&radius| radius >= mover.tightest && 2.0 * radius >= across)
        .find_map(|radius| {
            let length = change_length(across, radius);
            let end = lane.path.at(along + length).pos;
            // 換完之後在新的車道上還要空多遠
            let beyond = braking.max(mover.clear_to - length);
            (length < room)
                .then(|| LanePath::shift(from.pos, from.heading, end))
                .filter(|path| stays_on_road(lanes, to, path, half))
                .filter(|path| {
                    is_clear(path, beyond, half, speed, &passing, Body::moved)
                        && is_clear(path, beyond, half, speed, &stopping, Body::swept)
                })
        })
}

/// 橫移 across 公尺、半徑 radius，要往前開多遠
pub(super) fn change_length(across: f32, radius: f32) -> f32 {
    (across * (4.0 * radius - across)).sqrt()
}

/// 車身中心在 lane 的沿路 along，換過來最多用掉多長：換完時車頭要在下一條停止線的停車點前面，
/// 車身中心還在這條車道段上。車頭過了停止線、還沒過斑馬線時，那條線照樣算下一條（結果是負的，不能換）
pub(super) fn room_ahead(lane: &LaneStrip, along: f32, half_length: f32) -> f32 {
    lane.stops
        .iter()
        .map(|stop| stop.at - along - half_length)
        .find(|ahead| *ahead > -STOP_LINE_SETBACK)
        .map_or(f32::INFINITY, |ahead| ahead - STOP_AIM_BEFORE_LINE)
        .min(lane.path.length() - along)
}

/// 沿 path 換到第 to 條車道段，車身超出同方向那幾線的外緣不到 `EDGE_OVERHANG`
fn stays_on_road(lanes: &LaneNetwork, to: usize, path: &LanePath, half: Vec2) -> bool {
    let (lo, hi) = lanes
        .abreast(to)
        .map(|i| lanes.strips[i].across)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), (l, h)| {
            (lo.min(l), hi.max(h))
        });
    // 橫向是和車道垂直的那個座標
    let across = lanes.strips[to].heading.outward().yx().abs();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = (path.length() / STEP).ceil().max(0.0) as u16;
    (0..=steps).all(|k| {
        let body = Body::at(path.at(f32::from(k) * STEP), half);
        let (at, reach) = (body.pos.dot(across), body.extent(across));
        at - reach > lo - EDGE_OVERHANG && at + reach < hi + EDGE_OVERHANG
    })
}

/// other 在這條車道上（車身離中線不到 `SIDE_MARGIN`）：（車身中心沿路多遠, 那裡的方向），不在是 None
fn in_lane(lane: &LanePath, other: &Body) -> Option<(f32, Vec2)> {
    let (at, lateral) = lane.project(other.pos);
    let heading = lane.at(at).heading;
    (lateral.abs() <= other.extent(heading.perp()) + SIDE_MARGIN).then_some((at, heading))
}

/// other 在這條車道上、從後面追上來：我的車身中心沿這條車道在 along
fn closing_in(lane: &LanePath, along: f32, half_length: f32, speed: f32, other: &Body) -> bool {
    let Some((at, heading)) = in_lane(lane, other).filter(|&(at, _)| at <= along) else {
        return false;
    };
    let gap = along - half_length - (at + other.extent(heading));
    let faster = (other.velocity.dot(heading) - speed).max(0.0);
    gap < REAR_GAP + faster * REAR_TIME
}

/// 從現在的車速沿 path 開，開完再往前 beyond 公尺，車身四周都不會碰到 others：
/// 過了幾秒之後它們佔著哪裡，由 `after` 算
fn is_clear(
    path: &LanePath,
    beyond: f32,
    half: Vec2,
    speed: f32,
    others: &[&Body],
    after: fn(&Body, f32) -> Body,
) -> bool {
    let half = half + Vec2::splat(SIDE_MARGIN);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = ((path.length() + beyond) / STEP).ceil().max(0.0) as u16;
    (0..=steps).all(|k| {
        let distance = f32::from(k) * STEP;
        let me = Body::at(path.at(distance), half);
        // 一路加速，走到那裡最快要多久
        let time =
            ((speed * speed + 2.0 * COMFORT_ACCEL * distance).sqrt() - speed) / COMFORT_ACCEL;
        others.iter().all(|other| !me.overlaps(&after(other, time)))
    })
}

#[cfg(test)]
#[path = "npc_obstacles_tests.rs"]
mod tests;
