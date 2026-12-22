//! NPC 車跟車、看到路上的東西停下來：`straight_road`，沒有號誌

use super::super::test_drive::{no_signals, straight_road, TestDrive};
use super::*;
use bevy_rapier3d::prelude::{Collider, KinematicCharacterController, Velocity};

const FRAME_RATES: [f32; 4] = [10.0, 30.0, 60.0, 120.0];

/// 只有右邊那一線：前面擋住了就只能等
fn road(fps: f32) -> TestDrive {
    let mut layout = straight_road(false);
    layout.lanes.strips[1].left = None;
    TestDrive::new(layout, no_signals(), fps)
}

/// 右邊那一線上，車身中心在沿路 along 的汽車
fn car(drive: &mut TestDrive, along: f32, speed: f32) -> Entity {
    drive.npc(VehicleType::Car, NpcVehicle::new(1, None), along, speed)
}

/// 後車的車頭離前車的車尾多遠（兩台都是 4 m 長的汽車）
fn gap(drive: &TestDrive, behind: Entity, ahead: Entity) -> f32 {
    drive.pose(behind).0.y - drive.pose(ahead).0.y - 4.0
}

#[test]
fn npc_car_stops_2_m_behind_a_stopped_npc_car() {
    for fps in FRAME_RATES {
        let mut drive = road(fps);
        let ahead = car(&mut drive, 200.0, 0.0);
        let behind = car(&mut drive, 100.0, 14.0);
        // 前車幾乎不動：25 秒走不到 3 cm
        drive.world.get_mut::<Vehicle>(ahead).unwrap().max_speed = 0.001;
        let mut closest = f32::INFINITY;
        drive.run(25.0, |d| closest = closest.min(gap(d, behind, ahead)));
        assert!(drive.speed(behind) < 0.01, "{fps} fps");
        assert!((closest - 2.0).abs() < 0.1, "{fps} fps：隔 {closest} m");
    }
}

#[test]
fn npc_car_follows_a_slow_npc_car_at_its_speed() {
    // 前車最快 5 m/s：後車降到 5 m/s，跟在 2 m 加 1 秒的車程後面，途中不會更近
    for fps in FRAME_RATES {
        let mut drive = road(fps);
        let ahead = car(&mut drive, 200.0, 5.0);
        let behind = car(&mut drive, 100.0, 14.0);
        drive.world.get_mut::<Vehicle>(ahead).unwrap().max_speed = 5.0;
        let mut closest = f32::INFINITY;
        drive.run(60.0, |d| closest = closest.min(gap(d, behind, ahead)));
        assert!((drive.speed(behind) - 5.0).abs() < 0.05, "{fps} fps");
        assert!(closest > 6.5, "{fps} fps：最近 {closest} m");
        let at = gap(&drive, behind, ahead);
        assert!((at - 7.0).abs() < 0.5, "{fps} fps：最後隔 {at} m");
    }
}

#[test]
fn a_queue_of_npc_cars_pulls_away_and_stops_again_without_touching() {
    // 三台排在一起，第一台走 10 秒、再煞停：後面兩台跟著起步、跟著停，間距一直在 1.9 m 以上
    for fps in FRAME_RATES {
        let mut drive = road(fps);
        let cars = [200.0, 194.0, 188.0].map(|along| car(&mut drive, along, 0.0));
        let mut closest = f32::INFINITY;
        let mut watch = |d: &mut TestDrive| {
            for pair in cars.windows(2) {
                closest = closest.min(gap(d, pair[1], pair[0]));
            }
        };
        drive.run(10.0, &mut watch);
        assert!(drive.speed(cars[2]) > 8.0, "{fps} fps：最後一台沒跟上");
        // 路的盡頭換成第一台前面 40 m 的一台停著的車
        let at = drive.pose(cars[0]).0;
        drive.parked(VehicleType::Car, at + Vec2::NEG_Y * 44.0, Vec2::NEG_Y);
        drive.run(25.0, &mut watch);
        for car in cars {
            assert!(drive.speed(car) < 0.01, "{fps} fps：沒停");
        }
        assert!(closest > 1.9, "{fps} fps：最近 {closest} m");
        assert!(
            (gap(&drive, cars[1], cars[0]) - 2.0).abs() < 0.1,
            "{fps} fps"
        );
        assert!(
            (gap(&drive, cars[2], cars[1]) - 2.0).abs() < 0.1,
            "{fps} fps"
        );
    }
}

/// 汽車以 14 m/s 開向 60 m 外的東西（車道中間往右 off 公尺、碰撞體 collider、中心高 y、另外掛上 extra），
/// 最後車頭離它的中心多遠（過了是負的）
fn stops_before(collider: Collider, off: f32, y: f32, extra: impl Bundle) -> f32 {
    let mut drive = road(60.0);
    let me = car(&mut drive, 100.0, 14.0);
    let at = drive.front(me) + Vec2::new(off, -60.0);
    drive
        .world
        .spawn((Transform::from_xyz(at.x, y, at.y), collider, extra));
    drive.run(20.0, |_| ());
    drive.front(me).y - at.y
}

#[test]
fn npc_car_stops_3_m_before_people_cars_and_barriers() {
    let person = || Collider::capsule_y(0.55, 0.25);
    let controller = KinematicCharacterController::default;
    // 站著的人（路人、玩家、步行的警察都是角色控制器）：身體半徑 0.25 m
    let at = stops_before(person(), 0.0, 0.9, controller());
    assert!((at - 3.25).abs() < 0.1, "人：{at}");
    // 站在車道邊、車身會掃到的人也算；差 0.2 m 就掃不到了
    let at = stops_before(person(), 1.3, 0.9, controller());
    assert!((at - 3.25).abs() < 0.1, "車道邊的人：{at}");
    let at = stops_before(person(), 1.5, 0.9, controller());
    assert!(at < -10.0, "旁邊的人擋住了車：{at}");
    // 路障的拒馬橫在路上，厚 0.3 m
    let at = stops_before(Collider::cuboid(1.5, 0.5, 0.15), 0.0, 0.6, TrafficObstacle);
    assert!((at - 3.15).abs() < 0.1, "拒馬：{at}");
}

#[test]
fn npc_car_ignores_what_is_not_in_its_way() {
    let person = || Collider::capsule_y(0.55, 0.25);
    // 天橋上的人
    let controller = KinematicCharacterController::default();
    let at = stops_before(person(), 0.0, 6.0, controller);
    assert!(at < -10.0, "天橋上的人擋住了車：{at}");
    // 坐在車上的玩家：碰撞體關掉了
    let riding = (KinematicCharacterController::default(), ColliderDisabled);
    let at = stops_before(person(), 0.0, 0.9, riding);
    assert!(at < -10.0, "關掉的碰撞體擋住了車：{at}");
    // 不是車、人、路障的東西
    let at = stops_before(Collider::cuboid(0.5, 0.5, 0.5), 0.0, 0.6, ());
    assert!(at < -10.0, "沒有標記的東西擋住了車：{at}");
}

#[test]
fn npc_car_stops_3_m_behind_a_parked_car_or_scooter() {
    for (kind, half_length) in [
        (VehicleType::Car, 2.0),
        (VehicleType::Bus, 4.0),
        (VehicleType::Scooter, 0.9),
    ] {
        let mut drive = road(60.0);
        let me = car(&mut drive, 100.0, 14.0);
        let at = drive.front(me) + Vec2::new(0.0, -60.0);
        drive.parked(kind, at, Vec2::NEG_Y);
        drive.run(20.0, |_| ());
        let gap = drive.front(me).y - at.y - half_length;
        assert!((gap - 3.0).abs() < 0.1, "{kind:?}：隔 {gap} m");
    }
}

#[test]
fn npc_car_follows_a_car_driven_by_physics_at_its_real_speed() {
    // 警車由物理帶著走，`Vehicle` 的車速一直是 0：要看剛體的速度，不然會一直對著它煞車
    let mut drive = road(60.0);
    let me = car(&mut drive, 100.0, 8.0);
    let at = drive.pose(me).0 + Vec2::new(0.0, -15.0);
    let police = drive.parked(VehicleType::Car, at, Vec2::NEG_Y);
    drive
        .world
        .entity_mut(police)
        .insert(Velocity::linear(Vec3::NEG_Z * 8.0));
    let dt = drive.dt();
    let mut slowest = f32::INFINITY;
    drive.run(10.0, |d| {
        let mut transform = d.world.get_mut::<Transform>(police).unwrap();
        transform.translation.z -= 8.0 * dt;
        slowest = slowest.min(d.speed(me));
    });
    assert!(slowest > 7.5, "慢到 {slowest} m/s");
    assert!((gap(&drive, me, police) - 11.0).abs() < 0.3);
}

#[test]
fn a_car_too_close_behind_drops_back() {
    // 一樣快、只差 1 m（剛被切進來）：慢下來拉開，不會一直貼著；一秒的車距加上停車的 2 m
    for fps in [30.0, 60.0, 120.0] {
        let mut drive = road(fps);
        let front = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 105.0, 8.0);
        drive.world.get_mut::<Vehicle>(front).unwrap().max_speed = 8.0;
        let me = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 100.0, 8.0);
        drive.run(20.0, |_| ());
        let gap = drive.front(me).y - drive.front(front).y - 4.0;
        assert!((gap - 10.0).abs() < 0.5, "{fps} fps：{gap}");
    }
}
