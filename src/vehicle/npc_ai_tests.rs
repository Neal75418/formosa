//! NPC 車沿車道網開：五條路線繞圈、開場的位置、不開出地圖

use super::test_drive::{no_signals, straight_road, TestDrive, WEATHERS};
use super::*;
use crate::world::{ximending_layout, SurfaceKind};
use bevy::ecs::system::RunSystemOnce;

/// 路線上的車不停紅燈：車道段上沒有停止線
fn without_signals() -> MapLayout {
    let mut layout = ximending_layout();
    for strip in &mut layout.lanes.strips {
        strip.stops.clear();
    }
    layout
}

/// 車行道的範圍
fn carriageway(layout: &MapLayout) -> Vec<Rect> {
    layout
        .road_surfaces()
        .into_iter()
        .filter(|s| s.kind == SurfaceKind::Carriageway)
        .map(|s| s.rect)
        .collect()
}

/// p 離這些範圍最近幾公尺；在裡面是 0
fn distance_to(rects: &[Rect], p: Vec2) -> f32 {
    rects
        .iter()
        .map(|rect| p.distance(p.clamp(rect.min, rect.max)))
        .fold(f32::INFINITY, f32::min)
}

/// 繞一圈的紀錄
#[derive(Default, Debug)]
struct Lap {
    /// 回到起點那一截用了幾秒；沒繞完是 None
    seconds: Option<f32>,
    /// 車身中心離參考線最遠幾公尺
    worst_lateral: f32,
    /// 在彎裡時，車速最多超過限速多少（m/s）
    worst_overspeed: f32,
    /// 車身四個角離開車行道最遠幾公尺
    worst_outside: f32,
    /// 最大的煞車（m/s²）
    hardest_brake: f32,
    /// 開到不在路線上的車道段
    left_route: bool,
}

/// 一台車從路線的起點出發繞一圈，沒有號誌、沒有別的車
fn lap(
    layout: &MapLayout,
    name: &str,
    kind: VehicleType,
    weather: crate::core::WeatherType,
    fps: f32,
) -> Lap {
    let index = layout.routes.iter().position(|r| r.name == name).unwrap();
    let route = &layout.routes[index];
    let streets = carriageway(layout);
    let size = npc_chassis(kind).0;
    let half = Vec2::new(size.x, size.z) / 2.0;
    let mut drive = TestDrive::new(layout.clone(), no_signals(), fps).with_weather(weather);
    let length = layout.lanes.strips[route.start].path.length();
    let npc = NpcVehicle::new(route.start, Some(index));
    let car = drive.npc(kind, npc, length - 15.0, 0.0);
    let mut lap = Lap::default();
    let mut away = false;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for frame in 1..=(400.0 * fps) as u32 {
        let before = drive.speed(car);
        drive.step();
        let speed = drive.speed(car);
        lap.hardest_brake = lap.hardest_brake.max((before - speed) * fps);
        let (pos, heading) = drive.pose(car);
        let path = drive.driver(car).track.path(&layout.lanes);
        let (along, lateral) = path.project(pos);
        lap.worst_lateral = lap.worst_lateral.max(lateral.abs());
        if (0.0..path.length()).contains(&along) {
            let curvature = path.at(along).curvature;
            if curvature != 0.0 {
                let limit = cornering_limit(&mut drive, car, 1.0 / curvature.abs());
                lap.worst_overspeed = lap.worst_overspeed.max(speed - limit);
            }
        }
        let body = Body {
            pos,
            heading,
            half,
            velocity: Vec2::ZERO,
        };
        for corner in body.corners() {
            lap.worst_outside = lap.worst_outside.max(distance_to(&streets, corner));
        }
        let Track::Strip(strip) = drive.driver(car).track else {
            continue;
        };
        lap.left_route |= route.turn_at(strip).is_none();
        let home = layout.lanes.abreast(route.start).any(|i| i == strip);
        if home && away {
            #[allow(clippy::cast_precision_loss)]
            let seconds = frame as f32 / fps;
            lap.seconds = Some(seconds);
            break;
        }
        away |= !home;
    }
    lap
}

/// 這台車這時在半徑 radius 的彎裡的限速
fn cornering_limit(drive: &mut TestDrive, car: Entity, radius: f32) -> f32 {
    let world = &drive.world;
    let parts = (
        world.get::<Vehicle>(car).unwrap(),
        world.get::<VehiclePowerBand>(car).unwrap(),
        world.get::<VehicleBraking>(car).unwrap(),
        world.get::<VehicleSteering>(car).unwrap(),
        None,
        None,
    );
    let weather = world.resource::<WeatherState>();
    ability(parts, weather, world.resource::<VehicleConfig>()).cornering_speed(radius)
}

#[test]
fn a_bus_on_flat_tyres_cruises_no_faster_than_it_can() {
    let mut drive = TestDrive::new(straight_road(false), no_signals(), 60.0);
    let bus = drive.npc(VehicleType::Bus, NpcVehicle::new(0, None), 0.0, 0.0);
    let mut tyres = TireDamage::default();
    (0..4).for_each(|i| tyres.pop_tire(i));
    drive.world.entity_mut(bus).insert(tyres);
    drive.run(40.0, |_| ());
    // 四輪都爆，極速剩一半
    let top = drive.world.get::<Vehicle>(bus).unwrap().max_speed / 2.0;
    assert!(top < cruise_speed(VehicleType::Bus));
    assert!((drive.speed(bus) - top).abs() < 0.1, "{}", drive.speed(bus));
}

#[test]
fn a_cars_ability_counts_its_parts_its_tyres_and_the_weather() {
    use crate::core::WeatherType::{Clear, Stormy};
    // 量五樣：（極速、煞車、油門、抓地力、轉向）
    let measure = |weather, mods: VehicleModifications, flat: usize| {
        let mut drive =
            TestDrive::new(straight_road(false), no_signals(), 60.0).with_weather(weather);
        let car = drive.npc(VehicleType::Car, NpcVehicle::new(0, None), 0.0, 5.0);
        let mut tyres = TireDamage::default();
        (0..flat).for_each(|i| tyres.pop_tire(i));
        let world = &drive.world;
        let parts = (
            world.get::<Vehicle>(car).unwrap(),
            world.get::<VehiclePowerBand>(car).unwrap(),
            world.get::<VehicleBraking>(car).unwrap(),
            world.get::<VehicleSteering>(car).unwrap(),
            Some(&mods),
            Some(&tyres),
        );
        let weather = world.resource::<WeatherState>();
        let can = ability(parts, weather, world.resource::<VehicleConfig>());
        [
            can.max_speed,
            can.full_brake,
            can.full_throttle,
            can.traction,
            can.max_yaw_rate(5.0),
        ]
    };
    let stock = || VehicleModifications::default();
    let plain = measure(Clear, stock(), 0);
    let compared = |weather, mods, flat| {
        let changed = measure(weather, mods, flat);
        std::array::from_fn::<f32, 5, _>(|i| changed[i] / plain[i])
    };
    // 一級改裝是 1.1 倍，每一樣只影響自己的（抓地力也讓煞車、油門用得上更多）；四輪都爆：極速剩一半、轉向剩四成
    let up = ModLevel::Level1;
    let part = |change: fn(&mut VehicleModifications, ModLevel)| {
        let mut mods = stock();
        change(&mut mods, up);
        compared(Clear, mods, 0)
    };
    for (what, got, index, expected) in [
        ("變速箱", part(|m, l| m.transmission = l), 0, 1.1),
        ("煞車", part(|m, l| m.brakes = l), 1, 1.1),
        ("引擎", part(|m, l| m.engine = l), 2, 1.1),
        ("輪胎", part(|m, l| m.tires = l), 3, 1.1),
        ("懸吊", part(|m, l| m.suspension = l), 4, 1.1),
        ("爆胎的極速", compared(Clear, stock(), 4), 0, 0.5),
        ("爆胎的轉向", compared(Clear, stock(), 4), 4, 0.4),
    ] {
        assert!((got[index] - expected).abs() < 1e-3, "{what}：{got:?}");
    }
    let storm = compared(Stormy, stock(), 0);
    assert!(storm[3] < 0.9 && storm[4] < 0.9, "{storm:?}");
}

/// 開場的每台車，在 weather 裡各繞自己的路線一圈
fn everyone_laps_their_route(weather: crate::core::WeatherType) {
    let layout = without_signals();
    for (name, kind, _) in INITIAL_TRAFFIC {
        for fps in [30.0, 60.0, 120.0] {
            let what = format!("{name} 的{kind:?}、{weather:?}、{fps} fps");
            let lap = lap(&layout, name, kind, weather, fps);
            assert!(lap.seconds.is_some(), "{what}：沒繞完");
            assert!(!lap.left_route, "{what}：離開路線");
            assert!(lap.worst_lateral < 0.1, "{what}：偏 {}", lap.worst_lateral);
            assert!(
                lap.worst_overspeed < 0.1,
                "{what}：彎裡超速 {} m/s",
                lap.worst_overspeed
            );
            assert!(
                lap.hardest_brake < 3.2,
                "{what}：煞到 {} m/s²",
                lap.hardest_brake
            );
            // 公車長 8 m，轉彎時車尾會甩出去，照剛體轉的車身留不住
            let allowed = if kind == VehicleType::Bus { 0.2 } else { 0.0 };
            assert!(
                lap.worst_outside <= allowed,
                "{what}：車身離開車行道 {} m",
                lap.worst_outside
            );
        }
    }
}

#[test]
fn every_npc_car_laps_its_route_in_its_lane_when_clear() {
    everyone_laps_their_route(WEATHERS[0]);
}

#[test]
fn every_npc_car_laps_its_route_in_its_lane_when_rainy() {
    everyone_laps_their_route(WEATHERS[1]);
}

#[test]
fn every_npc_car_laps_its_route_in_its_lane_when_foggy() {
    everyone_laps_their_route(WEATHERS[2]);
}

#[test]
fn every_npc_car_laps_its_route_in_its_lane_when_stormy() {
    everyone_laps_their_route(WEATHERS[3]);
}

#[test]
fn every_npc_car_laps_its_route_in_its_lane_in_a_sandstorm() {
    everyone_laps_their_route(WEATHERS[4]);
}

#[test]
fn npc_cars_start_well_apart() {
    let layout = ximending_layout();
    let starts: Vec<(&str, Vec2)> = INITIAL_TRAFFIC
        .iter()
        .map(|(name, ..)| {
            let path = &layout.lanes.strips[layout.route(name).start].path;
            (*name, path.at(path.length()).pos)
        })
        .collect();
    for (i, (a, at)) in starts.iter().enumerate() {
        for (b, other) in &starts[i + 1..] {
            let gap = at.distance(*other);
            assert!(gap > 30.0, "{a} 和 {b} 的出發點只隔 {gap} m");
        }
    }
}

#[test]
fn an_npc_car_cruises_at_the_speed_of_its_kind() {
    for (kind, expected) in [
        (VehicleType::Car, 14.0),
        (VehicleType::Taxi, 14.0),
        (VehicleType::Bus, 11.0),
    ] {
        let mut drive = TestDrive::new(straight_road(false), no_signals(), 60.0);
        let car = drive.npc(kind, NpcVehicle::new(0, None), 100.0, 0.0);
        let mut quickest = 0.0_f32;
        drive.run(15.0, |d| quickest = quickest.max(d.speed(car)));
        assert!((drive.speed(car) - expected).abs() < 0.01, "{kind:?}");
        assert!(quickest < expected + 0.01, "{kind:?}：{quickest}");
    }
}

#[test]
fn an_npc_car_slows_to_a_stop_where_the_road_ends() {
    let mut drive = TestDrive::new(straight_road(false), no_signals(), 60.0);
    let car = drive.npc(VehicleType::Car, NpcVehicle::new(0, None), 1000.0, 14.0);
    drive.run(30.0, |_| ());
    // 路到 z −600 為止
    let front = drive.front(car);
    assert!(
        drive.speed(car) < 0.01 && (front.y + 600.0).abs() < 0.1,
        "{front}"
    );
}

#[test]
fn an_npc_car_never_leaves_the_map() {
    // 四邊各一台在邊界外 0.5 m、朝外開的車
    let layout = straight_road(false);
    let b = layout.bounds.clone();
    let mut drive = TestDrive::new(layout, no_signals(), 60.0);
    let cars = [
        (Vec2::new(b.max_x + 0.5, 0.0), Vec2::X),
        (Vec2::new(b.min_x - 0.5, 0.0), Vec2::NEG_X),
        (Vec2::new(0.0, b.max_z + 0.5), Vec2::Y),
        (Vec2::new(0.0, b.min_z - 0.5), Vec2::NEG_Y),
    ]
    .map(|(pos, heading)| {
        let car = drive.parked(VehicleType::Car, pos, heading);
        let npc = NpcVehicle {
            accel: 1.0,
            ..NpcVehicle::new(0, None)
        };
        drive.world.entity_mut(car).insert(npc);
        car
    });
    // 只跑運動，AI 不會讓車開到這裡
    drive
        .world
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(100));
    drive
        .world
        .run_system_once(npc_vehicle_motion_system)
        .unwrap();
    let at = cars.map(|car| drive.pose(car).0);
    assert_eq!((at[0].x, at[1].x), (b.max_x, b.min_x));
    assert_eq!((at[2].y, at[3].y), (b.max_z, b.min_z));
}

#[test]
fn a_car_in_a_lane_that_cannot_turn_moves_over_for_its_route() {
    // 每條路線的每一截，從離轉彎那一線最遠的車道出發：換得過去，還在路線上，車身中心沒有離開參考線
    let layout = without_signals();
    let mut changed = 0;
    for (index, route) in layout.routes.iter().enumerate() {
        for strip in 0..layout.lanes.strips.len() {
            let Some(turn) = route.turn_at(strip) else {
                continue;
            };
            let length = layout.lanes.strips[strip].path.length();
            // 短的一截換不完，照並排跟著轉的走
            if layout.lanes.lane_toward(strip, turn).is_none() || length < 60.0 {
                continue;
            }
            let mut drive = TestDrive::new(layout.clone(), no_signals(), 60.0);
            let car = drive.npc(
                VehicleType::Car,
                NpcVehicle::new(strip, Some(index)),
                2.0,
                5.0,
            );
            let mut last = strip;
            let mut worst = 0.0_f32;
            for _ in 0..60 * 60 {
                drive.step();
                let track = &drive.driver(car).track;
                let (_, lateral) = track.path(&layout.lanes).project(drive.pose(car).0);
                worst = worst.max(lateral.abs());
                match track {
                    Track::Strip(i) => last = *i,
                    Track::Link(_) => break,
                    Track::Change { .. } => {}
                }
            }
            let Track::Link(link) = drive.driver(car).track else {
                panic!("{} 的車道段 {strip} 一分鐘還沒開到底", route.name);
            };
            let link = &layout.lanes.links[link];
            assert_eq!(link.turn, turn, "{} 的車道段 {strip}", route.name);
            assert!(
                link.marked,
                "{} 的車道段 {strip} 沒換到能轉的那一線",
                route.name
            );
            assert_eq!(layout.lanes.lane_toward(last, turn), None);
            assert!(worst < 0.1, "{} 的車道段 {strip}：偏 {worst}", route.name);
            changed += 1;
        }
    }
    assert!(changed > 5, "只試到 {changed} 條");
}

// 跟車、看到障礙停下來
#[path = "npc_follow_tests.rs"]
mod follow;

// 真實地圖上，旁邊有別的車時換車道、進路口
#[path = "npc_beside_tests.rs"]
mod beside;

// 互相擋住、繞過停著的東西
#[path = "npc_stuck_tests.rs"]
mod stuck;

// 照號誌停
#[path = "npc_signals_drive_tests.rs"]
mod signals;

// 整張地圖一起跑的車流測試（號誌、物理、其他車）
#[path = "npc_traffic_tests.rs"]
mod traffic;
