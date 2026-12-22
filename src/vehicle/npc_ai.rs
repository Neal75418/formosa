//! NPC 車的駕駛：沿車道網開。每幀決定加速度與轉向，再照著移動

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_rapier3d::prelude::{Collider, ColliderDisabled, KinematicCharacterController, Velocity};

use super::npc_ahead::Ahead;
use super::npc_beside::{after_you, entering, Entering};
use super::npc_control::{
    cornering_speed, tightest_radius, yaw_rate, Limit, COMFORT_BRAKE, MIN_TURN_CIRCLE,
};
use super::npc_obstacles::{
    change_length, contact, obstacle_gap, plan_change, room_ahead, Body, Mover,
    STOP_AIM_BEFORE_LINE,
};
use super::npc_signals::stop_line_ahead;
use super::npc_stuck::{goes_first, STANDSTILL};
use super::vehicle_physics::{
    full_brake_decel, full_throttle_accel, get_weather_factor, speed_turn_factor,
    VehicleDynamicsModifiers,
};
#[allow(clippy::wildcard_imports)]
use super::*;
use crate::core::WeatherState;
use crate::world::{LaneNetwork, MapBounds, MapLayout, PathPoint, TrafficObstacle, Turn, ROAD_Y};

/// 排在 NPC 車後面停下時，離它的車尾多遠（公尺）
const QUEUE_GAP: f32 = 2.0;

/// 跟車的反應時間（秒）
const FOLLOW_TIME: f32 = 1.0;

/// 為了路線換車道時，橫移的半徑至少這麼大（公尺）：再小車身會斜得快橫過來，寧可不換、照這一線並排跟著轉
const ROUTE_CHANGE_RADIUS: f32 = 5.0;

/// 路線要換車道卻還沒換成：在來不及換的前這麼遠（公尺），先慢到用 `ROUTE_CHANGE_RADIUS` 換得過去的車速，
/// 讓旁邊並排的車先走，空檔才會出來；要連換幾線時，每一線都留這麼多
const HURRY_BEFORE: f32 = 5.0;

/// 停在不是 NPC 車的東西後面這麼久（秒），就換到旁邊的車道繞過去
const BYPASS_AFTER: f32 = 2.0;

/// 比照常煞停的距離再多看這麼遠（公尺）
const SIGHT_MARGIN: f32 = 5.0;

/// 比路面高這麼多以上的東西（天橋、屋頂上的人）不擋車（公尺）
const OVERHEAD: f32 = 2.0;

/// 巡航的車速（m/s）：汽車、計程車照市區道路的速限每小時 50 km，公車慢一點
fn cruise_speed(vehicle_type: VehicleType) -> f32 {
    match vehicle_type {
        VehicleType::Bus => 11.0,
        VehicleType::Car | VehicleType::Taxi | VehicleType::Scooter => 14.0,
    }
}

/// 路上的一個東西
#[derive(Clone, Copy)]
struct RoadUser {
    entity: Entity,
    body: Body,
    /// NPC 車的話，它要往哪裡去
    npc: Option<Heading>,
}

/// 別的 NPC 車要往哪裡去
#[derive(Clone, Copy)]
struct Heading {
    /// 正在換過去的車道段
    changing_to: Option<usize>,
    /// 正要開進的路口
    entering: Option<Entering>,
}

impl RoadUser {
    /// 換車道前要看的地方：它自己，和它正要換過去的那一線上同一個位置，免得兩台同時擠進同一線
    fn takes(&self, lanes: &LaneNetwork) -> impl Iterator<Item = Body> {
        let there = self.npc.and_then(|npc| npc.changing_to).map(|to| {
            let path = &lanes.strips[to].path;
            let on = path.at(path.project(self.body.pos).0);
            Body {
                pos: on.pos,
                heading: on.heading,
                velocity: on.heading * self.body.velocity.length(),
                ..self.body
            }
        });
        std::iter::once(self.body).chain(there)
    }
}

/// 前面擋著的一個東西，和它給的限制：在 `Limit::distance` 那裡最多跟它一樣快
struct Blocking {
    user: RoadUser,
    limit: Limit,
}

/// 車、人、路障：NPC 車要讓的東西。碰撞體關掉的（車上的玩家）不算
type InTheWay = (
    Or<(
        With<Vehicle>,
        With<KinematicCharacterController>,
        With<TrafficObstacle>,
    )>,
    Without<ColliderDisabled>,
);

/// 碰撞體在平面上佔的長方形；整個在 `OVERHEAD` 以上的是 None。
/// 車速：物理帶著走的車（警車、玩家的車）看剛體的速度，其餘的車看 `Vehicle`，人與路障當成不動
fn body_of(
    transform: &Transform,
    collider: &Collider,
    vehicle: Option<&Vehicle>,
    velocity: Option<&Velocity>,
) -> Option<Body> {
    let aabb = collider.raw.compute_local_aabb();
    if transform.translation.y + aabb.mins.y > ROAD_Y + OVERHEAD {
        return None;
    }
    let half = aabb.half_extents();
    let forward = transform.forward();
    let heading = Vec2::new(forward.x, forward.z).normalize_or(Vec2::NEG_Y);
    Some(Body {
        pos: transform.translation.xz(),
        heading,
        half: Vec2::new(half.x, half.z),
        velocity: match (vehicle, velocity) {
            (Some(_), Some(velocity)) => velocity.linvel.xz(),
            (Some(vehicle), None) => heading * vehicle.current_speed,
            (None, _) => Vec2::ZERO,
        },
    })
}

/// 一台車這一幀的能力，天氣、改裝、爆胎都算進去
struct Ability<'a> {
    vehicle: &'a Vehicle,
    steering: &'a VehicleSteering,
    config: &'a VehicleConfig,
    traction: f32,
    handling: f32,
    max_speed: f32,
    full_brake: f32,
    full_throttle: f32,
}

impl Ability<'_> {
    /// 車速 speed 時最大的轉向角速度（rad/s）
    fn max_yaw_rate(&self, speed: f32) -> f32 {
        let ratio = (speed / self.vehicle.max_speed).clamp(0.0, 1.0);
        let low = self.config.physics.torque_low_speed_ratio;
        let factor = speed_turn_factor(ratio, low, self.steering.high_speed_turn_factor);
        self.vehicle.turn_speed * self.steering.handling * self.handling * factor
    }

    /// 半徑 radius 的彎開多快
    fn cornering_speed(&self, radius: f32) -> f32 {
        cornering_speed(radius, self.traction, |v| self.max_yaw_rate(v))
    }

    /// 現在這個車速不用先減速就轉得過去的最小半徑
    fn tightest_radius(&self) -> f32 {
        let speed = self.vehicle.current_speed;
        tightest_radius(speed, self.traction, |v| self.max_yaw_rate(v)).max(MIN_TURN_CIRCLE)
    }
}

/// 讀一台車的能力要的組件
type AbilityParts<'a> = (
    &'a Vehicle,
    &'a VehiclePowerBand,
    &'a VehicleBraking,
    &'a VehicleSteering,
    Option<&'a VehicleModifications>,
    Option<&'a TireDamage>,
);

fn ability<'a>(
    (vehicle, power_band, braking, steering, mods, tires): AbilityParts<'a>,
    weather: &WeatherState,
    config: &'a VehicleConfig,
) -> Ability<'a> {
    let modifiers = VehicleDynamicsModifiers::new(mods, None, tires);
    let traction =
        get_weather_factor(weather, &config.weather.traction_params()) * modifiers.traction;
    let handling = get_weather_factor(weather, &config.weather.handling_params())
        * mods.map_or(1.0, |m| m.suspension.multiplier())
        * tires.map_or(1.0, |t| 1.0 - t.handling_penalty);
    Ability {
        vehicle,
        steering,
        config,
        traction,
        handling,
        max_speed: vehicle.max_speed * modifiers.speed,
        full_brake: full_brake_decel(braking, &modifiers, traction),
        full_throttle: full_throttle_accel(
            vehicle,
            power_band,
            &config.physics,
            &modifiers,
            traction,
        ),
    }
}

/// 每幀決定每台 NPC 車的加速度與轉向：沿車道網前進，照彎道、停止線、前面的車與人減速，路線要轉彎時先換到能轉的車道
#[allow(clippy::type_complexity)]
pub fn npc_vehicle_ai(
    time: Res<Time>,
    layout: Res<MapLayout>,
    network: Res<SignalNetwork>,
    weather: Res<WeatherState>,
    config: Res<VehicleConfig>,
    road_users: Query<
        (
            Entity,
            &Transform,
            &Collider,
            Option<&Vehicle>,
            Option<&Velocity>,
        ),
        InTheWay,
    >,
    mut cars: Query<(
        Entity,
        &Transform,
        &mut NpcVehicle,
        &Vehicle,
        &VehiclePowerBand,
        &VehicleBraking,
        &VehicleSteering,
        Option<&VehicleModifications>,
        Option<&TireDamage>,
    )>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let changing_to = |npc: &NpcVehicle| match npc.track {
        Track::Change { to, .. } => Some(to),
        Track::Strip(_) | Track::Link(_) => None,
    };
    let headed = |(car, transform, npc, vehicle): (Entity, &Transform, &NpcVehicle, &Vehicle)| {
        let pos = transform.translation.xz();
        // 被擋著停住的不知道什麼時候走得了，旁邊的車不等它先過路口
        let moving_on = npc.blocked.is_none();
        Heading {
            changing_to: changing_to(npc),
            entering: enters(car, npc, vehicle, &layout, pos).filter(|_| moving_on),
        }
    };
    let mut users: Vec<RoadUser> = road_users
        .iter()
        .filter_map(|(entity, transform, collider, vehicle, velocity)| {
            let car = cars.get(entity).ok();
            Some(RoadUser {
                entity,
                body: body_of(transform, collider, vehicle, velocity)?,
                npc: car.map(|(car, at, npc, vehicle, ..)| headed((car, at, npc, vehicle))),
            })
        })
        .collect();
    let waiting: HashMap<Entity, Entity> = cars
        .iter()
        .filter_map(|(entity, _, npc, ..)| Some((entity, npc.blocked?.0)))
        .collect();
    for (entity, transform, mut npc, vehicle, power_band, braking, steering, mods, tires) in
        &mut cars
    {
        let parts = (vehicle, power_band, braking, steering, mods, tires);
        let ability = ability(parts, &weather, &config);
        if goes_first(entity, &waiting) {
            npc.going_past.extend(waiting.get(&entity));
        }
        let mut others = users.clone();
        others.retain(|user| user.entity != entity);
        drive(
            entity, &mut npc, transform, &ability, &others, &layout, &network, dt,
        );
        // 這一幀才決定要換的，後面的車也要看得到
        let me = users.iter_mut().find(|user| user.entity == entity);
        if let Some(heading) = me.and_then(|user| user.npc.as_mut()) {
            heading.changing_to = changing_to(&npc);
        }
    }
}

/// 車走到現在這一段的底就接到下一段；回傳車身中心在現在這一段上的（沿路距離, 往右的偏差）
fn advance(
    npc: &mut NpcVehicle,
    lanes: &LaneNetwork,
    wish: impl Fn(usize) -> Option<Turn>,
    pos: Vec2,
) -> (f32, f32) {
    loop {
        let path = npc.track.path(lanes);
        let (along, lateral) = path.project(pos);
        if along < path.length() {
            return (along, lateral);
        }
        match npc.track.next(lanes, &wish) {
            Some((next, _)) => npc.track = next,
            None => return (along, lateral),
        }
    }
}

/// 車身中心在 pos 的 NPC 車 car 正要開進的路口；前面沒有路口是 None
fn enters(
    car: Entity,
    npc: &NpcVehicle,
    vehicle: &Vehicle,
    layout: &MapLayout,
    pos: Vec2,
) -> Option<Entering> {
    let wish = |strip: usize| layout.routes[npc.route?].turn_at(strip);
    let (link, progress) = entering(&npc.track, &layout.lanes, wish, pos)?;
    let link = &layout.lanes.links[link];
    Some(Entering {
        car,
        from: link.from,
        to: link.to,
        progress,
        turning: link.turn != Turn::Straight,
        bus: vehicle.vehicle_type == VehicleType::Bus,
        half_length: npc_chassis(vehicle.vehicle_type).0.z / 2.0,
        speed: vehicle.current_speed,
    })
}

/// 決定一台車這一幀的加速度與轉向
#[allow(clippy::too_many_arguments)]
fn drive(
    me: Entity,
    npc: &mut NpcVehicle,
    transform: &Transform,
    ability: &Ability,
    others: &[RoadUser],
    layout: &MapLayout,
    network: &SignalNetwork,
    dt: f32,
) {
    let lanes = &layout.lanes;
    let route = npc.route.map(|i| &layout.routes[i]);
    let wish = |strip: usize| route.and_then(|r| r.turn_at(strip));
    let speed = ability.vehicle.current_speed.max(0.0);
    let size = npc_chassis(ability.vehicle.vehicle_type).0;
    let half = Vec2::new(size.x, size.z) / 2.0;
    let gap = obstacle_gap(ability.vehicle.vehicle_type);
    let pos = transform.translation.xz();
    let (mut along, mut lateral) = advance(npc, lanes, wish, pos);
    if let Track::Strip(strip) = npc.track {
        let turn = wish(strip);
        let from = lanes.strips[strip].path.at(along);
        if let Some(track) = change_lane(npc, lanes, strip, turn, from, half, ability, others) {
            npc.track = track;
            (along, lateral) = npc.track.path(lanes).project(pos);
        }
    }
    let slow_to_change = match npc.track {
        Track::Strip(strip) => slow_to_change(lanes, strip, wish(strip), pos, half, ability),
        Track::Change { .. } | Track::Link(_) => None,
    };
    // 和旁邊那一線的車在路口裡會碰頭的：排在前面的先進路口
    let mine = enters(me, npc, ability.vehicle, layout, pos);
    let take_turns = others.iter().filter_map(|user| {
        let other = user.npc?.entering?;
        after_you(mine.as_ref()?, &other, lanes, QUEUE_GAP, FOLLOW_TIME)
    });

    let sight =
        speed * speed / (2.0 * COMFORT_BRAKE) + speed * FOLLOW_TIME + half.y + gap + SIGHT_MARGIN;
    let ahead = Ahead::new(lanes, &npc.track, along, wish, sight);
    let mut held = npc.held_line;
    let full_brake = ability.full_brake;
    let line = stop_line_ahead(&ahead, half.y, speed, full_brake, network, &mut held);
    let mut blocking = in_the_way(&ahead, half, gap, sight, others);
    // 互相擋住、輪到我先走：不理會那幾台，每一台直到不擋路或動起來
    npc.going_past.retain(|&other| {
        blocking
            .iter()
            .any(|b| b.user.entity == other && b.user.body.velocity.length() < STANDSTILL)
    });
    blocking.retain(|b| !npc.going_past.contains(&b.user.entity));
    let accel = road_limits(&ahead, ability, half, line)
        .chain(blocking.iter().map(|b| b.limit))
        .chain(slow_to_change)
        .chain(take_turns)
        .map(|limit| limit.accel(speed, full_brake, dt))
        .fold(ability.full_throttle, f32::min);
    let blocked = stopped_behind(&blocking, speed, dt).map(|user| {
        let before = npc.blocked.filter(|(other, _)| *other == user.entity);
        // NPC 車會自己走；前面是紅燈時，擋著的車也可能只是在等燈
        let counts = user.npc.is_none() && line.is_none();
        let seconds = before.map_or(0.0, |(_, seconds)| seconds) + dt;
        (user.entity, if counts { seconds } else { 0.0 })
    });

    let forward = transform.forward();
    let heading = Vec2::new(forward.x, forward.z).normalize_or_zero();
    let on = npc.track.path(lanes).at(along);
    npc.yaw_rate = yaw_rate(on, lateral, heading, speed, ability.max_yaw_rate(speed));
    npc.accel = accel;
    npc.held_line = held;
    npc.blocked = blocked;
}

/// 在第 strip 條車道段上，為了 turn 還要換幾線，和全部換完最少要多長：每一線用 `ROUTE_CHANGE_RADIUS`，
/// 再加 `HURRY_BEFORE`
fn changes_to_make(lanes: &LaneNetwork, strip: usize, turn: Option<Turn>) -> (Option<usize>, f32) {
    let toward = |at: usize| lanes.lane_toward(at, turn?);
    let (lo, hi) = lanes.strips[strip].across;
    let each = change_length(hi - lo, ROUTE_CHANGE_RADIUS) + HURRY_BEFORE;
    #[allow(clippy::cast_precision_loss)]
    let count = std::iter::successors(toward(strip), |&at| toward(at)).count() as f32;
    (toward(strip), count * each)
}

/// 路線要換車道、還沒換到時的限制：剩下的路只夠換完時，要慢到用最小的半徑換得過去
fn slow_to_change(
    lanes: &LaneNetwork,
    strip: usize,
    turn: Option<Turn>,
    pos: Vec2,
    half: Vec2,
    ability: &Ability,
) -> Option<Limit> {
    let (to, needed) = changes_to_make(lanes, strip, turn);
    let lane = &lanes.strips[to?];
    Some(Limit {
        distance: room_ahead(lane, lane.path.project(pos).0, half.y) - needed,
        speed: ability.cornering_speed(ROUTE_CHANGE_RADIUS),
        reaction: 0.0,
    })
}

/// 該換到旁邊的車道、又換得過去時，換過去的橫移：路線要做 turn、這一線做不到，
/// 或停在不會動的東西後面 `BYPASS_AFTER` 秒了，要繞過去（路線要的那一線先試，再來是左邊、右邊）
#[allow(clippy::too_many_arguments)]
fn change_lane(
    npc: &NpcVehicle,
    lanes: &LaneNetwork,
    strip: usize,
    turn: Option<Turn>,
    from: PathPoint,
    half: Vec2,
    ability: &Ability,
    others: &[RoadUser],
) -> Option<Track> {
    let tightest = ability.tightest_radius();
    let (target, _) = changes_to_make(lanes, strip, turn);
    let for_route = Mover {
        from,
        half,
        speed: ability.vehicle.current_speed.max(0.0),
        tightest: tightest.max(ROUTE_CHANGE_RADIUS),
        clear_to: 0.0,
        reserve: target.map_or(0.0, |to| changes_to_make(lanes, to, turn).1),
    };
    // 繞過去：車尾要能超過擋著的那一個
    let bypass = npc
        .blocked
        .filter(|(_, seconds)| *seconds >= BYPASS_AFTER)
        .and_then(|(blocker, _)| others.iter().find(|u| u.entity == blocker))
        .map(|blocker| {
            let far = (blocker.body.pos - from.pos).dot(from.heading);
            Mover {
                tightest,
                clear_to: far + blocker.body.extent(from.heading) + half.y,
                reserve: 0.0,
                ..for_route
            }
        });
    let here = &lanes.strips[strip];
    let ways_round = [target, here.left, here.right]
        .into_iter()
        .flatten()
        .filter_map(|to| Some((to, bypass?)));
    let ways: Vec<(usize, Mover)> = target
        .map(|to| (to, for_route))
        .into_iter()
        .chain(ways_round)
        .collect();
    if ways.is_empty() {
        return None;
    }
    let bodies: Vec<Body> = others.iter().flat_map(|u| u.takes(lanes)).collect();
    ways.into_iter().find_map(|(to, mover)| {
        let path = plan_change(lanes, to, &mover, &bodies)?;
        Some(Track::Change { to, path })
    })
}

/// 路上本來就有的限制：巡航、彎道、路的盡頭、停止線（line 是車頭離它多遠）
fn road_limits<'a>(
    ahead: &'a Ahead,
    ability: &'a Ability,
    half: Vec2,
    line: Option<f32>,
) -> impl Iterator<Item = Limit> + 'a {
    let at = |distance: f32, speed: f32| Limit {
        distance,
        speed,
        reaction: 0.0,
    };
    let cruise = cruise_speed(ability.vehicle.vehicle_type).min(ability.max_speed);
    let end = ahead.end.map(|end| at(end - half.y, 0.0));
    let line = line.map(|distance| at(distance - STOP_AIM_BEFORE_LINE, 0.0));
    let curves = ahead
        .curves()
        .map(move |(distance, radius)| at(distance, ability.cornering_speed(radius)));
    std::iter::once(at(0.0, cruise))
        .chain(end)
        .chain(line)
        .chain(curves)
}

/// 照 ahead 開 sight 公尺以內會碰到的每一個東西；不是 NPC 車的，停在它前面 gap 公尺
fn in_the_way(
    ahead: &Ahead,
    half: Vec2,
    gap: f32,
    sight: f32,
    others: &[RoadUser],
) -> Vec<Blocking> {
    others
        .iter()
        .filter_map(|&user| {
            let hit = contact(ahead, half, sight, &user.body)?;
            let gap = if user.npc.is_some() { QUEUE_GAP } else { gap };
            // 離得比 gap 還近（被切進來、兩台併到同一線）就開得比它慢，讓距離拉開，貼上時是停著的
            let limit = Limit {
                distance: hit.distance - gap,
                speed: hit.speed * (hit.distance / gap).min(1.0),
                reaction: FOLLOW_TIME,
            };
            Some(Blocking { user, limit })
        })
        .collect()
}

/// 車已經停著的話，是停在誰後面（最近的那一個）；不是因為前面有東西才停的是 None
fn stopped_behind(blocking: &[Blocking], speed: f32, dt: f32) -> Option<RoadUser> {
    if speed >= STANDSTILL {
        return None;
    }
    blocking
        .iter()
        .filter(|b| b.limit.allowed(dt) < STANDSTILL)
        .min_by(|a, b| a.limit.distance.total_cmp(&b.limit.distance))
        .map(|b| b.user)
}

/// NPC 車照 `npc_vehicle_ai` 決定的加速度與轉向移動；不倒車、不開出地圖
pub fn npc_vehicle_motion_system(
    time: Res<Time>,
    map_bounds: Res<MapBounds>,
    mut cars: Query<(&mut Transform, &mut Vehicle, &NpcVehicle)>,
) {
    let dt = time.delta_secs();
    for (mut transform, mut vehicle, npc) in &mut cars {
        let speed = vehicle.current_speed + npc.accel * dt;
        vehicle.current_speed = speed.clamp(0.0, vehicle.max_speed);
        // 先轉一半、往前走、再轉另一半：一幀的弧用中間的方向走，才不會每幀都往彎內偏。Bevy 繞 Y 軸轉正的是往左
        let half_turn = Quat::from_rotation_y(-npc.yaw_rate * dt / 2.0);
        transform.rotate(half_turn);
        let step = transform.forward() * vehicle.current_speed * dt;
        transform.translation += step;
        transform.rotate(half_turn);
        let (x, z) = map_bounds.clamp_position(transform.translation.x, transform.translation.z);
        transform.translation.x = x;
        transform.translation.z = z;
    }
}

/// 這個世界裡 NPC 車會讓的東西：給別的模組的測試確認自己生成的車、人、路障看得到
#[cfg(test)]
pub fn seen_by_npc_cars(world: &mut World) -> std::collections::HashSet<Entity> {
    world
        .query_filtered::<(
            Entity,
            &Transform,
            &Collider,
            Option<&Vehicle>,
            Option<&Velocity>,
        ), InTheWay>()
        .iter(world)
        .filter(|(_, transform, collider, vehicle, velocity)| {
            body_of(transform, collider, *vehicle, *velocity).is_some()
        })
        .map(|(entity, ..)| entity)
        .collect()
}

#[cfg(test)]
#[path = "npc_ai_tests.rs"]
mod tests;
