//! NPC 車卡住時怎麼脫身：互相擋住、停在不會動的東西後面，在 `straight_road` 上

use super::super::test_drive::{no_signals, signal_ahead, straight_road, TestDrive};
use super::*;
use crate::world::{LanePath, TrafficObstacle};
use bevy_rapier3d::prelude::{Collider, KinematicCharacterController};
use TrafficLightState::{Green, Red};

const FRAME_RATES: [f32; 3] = [30.0, 60.0, 120.0];

/// 車身佔的地方
fn body(drive: &TestDrive, car: Entity) -> Body {
    let world = &drive.world;
    let (transform, collider) = (world.get(car).unwrap(), world.get(car).unwrap());
    body_of(transform, collider, None, None).expect("在地上")
}

/// `straight_road` 右邊再多一線：中線在 x 5.25（索引 2）
fn three_lanes() -> MapLayout {
    let mut layout = straight_road(false);
    let mut third = layout.lanes.strips[1].clone();
    third.across = (3.5, 7.0);
    third.path = LanePath::line(Vec2::new(5.25, 600.0), Vec2::new(5.25, -600.0));
    third.left = Some(1);
    layout.lanes.strips.push(third);
    layout.lanes.strips[1].right = Some(2);
    layout
}

/// 從第 from 線換到第 to 線的車，剛要出發：沿路 along 開始，往前 20 m 換完
fn changing(drive: &mut TestDrive, from: usize, to: usize, along: f32) -> Entity {
    let lanes = drive.world.resource::<MapLayout>().lanes.clone();
    let begin = lanes.strips[from].path.at(along);
    let end = lanes.strips[to].path.at(along + 20.0).pos;
    let path = LanePath::shift(begin.pos, begin.heading, end);
    let npc = NpcVehicle {
        track: Track::Change { to, path },
        ..NpcVehicle::new(from, None)
    };
    drive.npc(VehicleType::Car, npc, 0.0, 0.0)
}

#[test]
fn two_cars_changing_into_each_others_lane_get_out_of_it() {
    // 並排的兩台互換車道：開到一半都看到對方擋在前面，停著等對方。其中一台先走，另一台等它過去再走
    for fps in FRAME_RATES {
        let mut drive = TestDrive::new(straight_road(false), no_signals(), fps);
        let cars = [(0, 1), (1, 0)].map(|(from, to)| changing(&mut drive, from, to, 100.0));
        let (mut first, mut blocked) = ([false; 2], 0.0);
        let (mut going, mut starts, mut crept) = (false, 0, 0.0_f32);
        let dt = drive.dt();
        drive.run(20.0, |d| {
            let mut now = false;
            for i in [0, 1] {
                if d.driver(cars[i]).going_past == [cars[1 - i]] {
                    (first[i], now) = (true, true);
                    crept += d.speed(cars[1 - i]) * dt;
                }
            }
            starts += u32::from(now && !going);
            going = now;
            if cars.iter().all(|&car| d.speed(car) < STANDSTILL) {
                blocked += dt;
            }
        });
        assert!(first[0] != first[1], "{fps} fps：{first:?}");
        // 放行一次就走完；另一台停好等著，不跟著往前蹭
        assert_eq!(starts, 1, "{fps} fps：放行中斷又重來");
        assert!(crept < 0.1, "{fps} fps：等的那台往前蹭了 {crept} m");
        // 一開始起步那幾幀也算
        assert!(blocked < 0.5, "{fps} fps：一起停了 {blocked} 秒");
        for (car, lane) in cars.into_iter().zip([1, 0]) {
            assert_eq!(drive.driver(car).track, Track::Strip(lane), "{fps} fps");
            assert!(drive.speed(car) > 10.0, "{fps} fps：{}", drive.speed(car));
            assert!(drive.driver(car).going_past.is_empty(), "{fps} fps");
        }
        let (a, b) = (body(&drive, cars[0]), body(&drive, cars[1]));
        assert!(!a.overlaps(&b), "{fps} fps：還疊在一起");
    }
}

#[test]
fn a_car_blocked_by_two_others_at_once_gets_out_of_it() {
    // 左右兩台同時切進中間那一線，中間那台夾在兩台之間，同時和兩台互相擋住。
    // 誰先走看 `Entity` 的排序，三台輪流排第一都要解得開
    for first in 0..3 {
        let mut drive = TestDrive::new(three_lanes(), no_signals(), 60.0);
        let mut cars = [Entity::PLACEHOLDER; 3];
        for k in 0..3 {
            let which = (first + k) % 3;
            cars[which] = match which {
                0 => drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 100.0, 0.0),
                1 => changing(&mut drive, 0, 1, 100.5),
                _ => changing(&mut drive, 2, 1, 100.5),
            };
        }
        drive.run(30.0, |_| ());
        for (i, car) in cars.into_iter().enumerate() {
            let npc = drive.driver(car);
            assert!(drive.speed(car) > 10.0, "{first} 先：第 {i} 台 {npc:?}");
            assert!(npc.going_past.is_empty(), "{first} 先：第 {i} 台 {npc:?}");
        }
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            let (a, b) = (body(&drive, cars[a]), body(&drive, cars[b]));
            assert!(!a.overlaps(&b), "{first} 先：還疊在一起");
        }
    }
}

#[test]
fn a_car_going_first_looks_again_once_the_other_one_moves() {
    // 輪到我先走，不理會擋在前面 4 m 的那台；它動起來就又算擋路，跟在它後面
    for (speed, ignored) in [(0.0, true), (3.0, false)] {
        let mut drive = TestDrive::new(straight_road(false), no_signals(), 60.0);
        let other = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 108.0, speed);
        let npc = NpcVehicle {
            going_past: vec![other],
            ..NpcVehicle::new(1, None)
        };
        let me = drive.npc(VehicleType::Car, npc, 100.0, 5.0);
        drive.step();
        let npc = drive.driver(me);
        assert_eq!(npc.going_past.contains(&other), ignored, "{speed}");
        assert_eq!(npc.accel > 0.0, ignored, "{speed}：{}", npc.accel);
    }
}

#[test]
fn two_cars_do_not_pull_into_the_same_gap_together() {
    // 左右兩線都停著車，只有中間空著；排在後面的兩台同時要繞：一台先，另一台等它過去，不會擠在一起
    for fps in FRAME_RATES {
        let mut drive = TestDrive::new(three_lanes(), no_signals(), fps);
        let cars =
            [0, 2].map(|lane| drive.npc(VehicleType::Car, NpcVehicle::new(lane, None), 100.0, 0.0));
        for car in cars {
            let at = drive.front(car) + Vec2::new(0.0, -6.0);
            drive.parked(VehicleType::Car, at, Vec2::NEG_Y);
        }
        drive.run(25.0, |d| {
            let (a, b) = (body(d, cars[0]), body(d, cars[1]));
            assert!(!a.overlaps(&b), "{fps} fps：疊在一起");
        });
        for car in cars {
            assert_eq!(drive.driver(car).track, Track::Strip(1), "{fps} fps");
            assert!(drive.speed(car) > 10.0, "{fps} fps");
        }
    }
}

/// 汽車在第 lane 線開向 60 m 外的東西，跑 30 秒：（途中有沒有碰到, 停過幾秒, 最後超過它幾公尺, 走過的車道）
fn goes_round(
    fps: f32,
    lane: usize,
    beside: &[f32],
    collider: Collider,
    extra: impl Bundle,
) -> (bool, f32, f32, Vec<usize>) {
    let mut drive = TestDrive::new(straight_road(false), no_signals(), fps);
    let me = drive.npc(VehicleType::Car, NpcVehicle::new(lane, None), 100.0, 14.0);
    let at = drive.front(me) + Vec2::new(0.0, -60.0);
    let obstacle = drive
        .world
        .spawn((Transform::from_xyz(at.x, 0.75, at.y), collider, extra))
        .id();
    // 旁邊那一線上停著的車，離障礙多遠（往前是正的）
    for ahead in beside {
        drive.parked(
            VehicleType::Car,
            Vec2::new(-at.x, at.y - ahead),
            Vec2::NEG_Y,
        );
    }
    let (mut touched, mut stood) = (false, 0.0);
    let mut used = Vec::new();
    let dt = drive.dt();
    drive.run(30.0, |d| {
        touched |= body(d, me).overlaps(&body(d, obstacle));
        if d.speed(me) < STANDSTILL {
            stood += dt;
        }
        if let Track::Strip(i) = d.driver(me).track {
            if used.last() != Some(&i) {
                used.push(i);
            }
        }
    });
    (touched, stood, at.y - drive.front(me).y, used)
}

#[test]
fn npc_car_goes_round_what_does_not_move() {
    // 停 2 秒還在就從旁邊那一線繞過去，不碰到它：停著的車、站著的人、路障的拒馬
    for fps in FRAME_RATES {
        for lane in [0, 1] {
            let controller = KinematicCharacterController::default();
            let person = goes_round(fps, lane, &[], Collider::capsule_y(0.55, 0.25), controller);
            let barrier = Collider::cuboid(1.5, 0.5, 0.15);
            let barrier = goes_round(fps, lane, &[], barrier, TrafficObstacle);
            let parked = goes_round(
                fps,
                lane,
                &[],
                Collider::cuboid(1.0, 0.75, 2.0),
                VehiclePreset::car().into_components(),
            );
            for (what, result) in [("人", person), ("拒馬", barrier), ("車", parked)] {
                let (touched, stood, past, used) = result;
                let what = format!("{fps} fps、第 {lane} 線的{what}");
                assert!(!touched, "{what}：碰到了");
                assert!((2.0..4.0).contains(&stood), "{what}：停了 {stood} 秒");
                assert!(past > 50.0, "{what}：只超過 {past} m");
                assert_eq!(used, [lane, 1 - lane], "{what}");
            }
        }
    }
}

#[test]
fn npc_car_waits_when_there_is_no_way_round() {
    // 旁邊那一線也停著車：一直等
    let parked = || {
        (
            Collider::cuboid(1.0, 0.75, 2.0),
            VehiclePreset::car().into_components(),
        )
    };
    let (collider, extra) = parked();
    let (touched, _, past, used) = goes_round(60.0, 1, &[0.0], collider, extra);
    assert!(!touched && (past + 5.0).abs() < 0.1, "離它 {} m", -past);
    assert_eq!(used, [1]);
    // 旁邊那一台只再往前 6 m：換得過去，但車身過不了障礙，也是等
    let (collider, extra) = parked();
    let (_, _, _, used) = goes_round(60.0, 1, &[6.0], collider, extra);
    assert_eq!(used, [1]);
    // 旁邊那一台再往前 40 m：繞得過去，之後停在它後面，再換回來
    let (collider, extra) = parked();
    let (touched, _, past, used) = goes_round(60.0, 1, &[40.0], collider, extra);
    assert!(!touched && past > 50.0, "超過 {past} m");
    assert_eq!(used, [1, 0, 1]);
}

#[test]
fn npc_car_queues_behind_the_players_car_at_a_red_light() {
    // 玩家的車停在紅燈前（車頭離線 1 m），NPC 車排在它後面：紅燈的 13 秒都等；綠燈了它還不走，才繞過去
    for fps in FRAME_RATES {
        let mut drive = TestDrive::new(straight_road(true), signal_ahead(Red), fps);
        let player = drive.parked(VehicleType::Bus, Vec2::new(1.75, 5.0), Vec2::NEG_Y);
        let me = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 550.0, 10.0);
        let light = |d: &TestDrive| d.world.resource::<SignalNetwork>().light(0, 0);
        drive.run(12.5, |d| {
            assert_eq!(light(d), Red);
            assert_eq!(d.driver(me).track, Track::Strip(1), "{fps} fps");
        });
        // 停在公車後面 3 m：公車尾在線前 9 m
        let front = drive.front(me).y;
        assert!((front - 12.0).abs() < 0.1, "{fps} fps：{front}");
        // 綠燈了它還不走：等 2 秒，從左邊繞過去，不碰到它，也不闖紅燈
        let mut waited = 0.0;
        let dt = drive.dt();
        drive.run(5.0, |d| {
            if light(d) == Green && d.driver(me).track == Track::Strip(1) {
                waited += dt;
            }
        });
        assert!((2.0..2.2).contains(&waited), "{fps} fps：等了 {waited} 秒");
        let mut crossed = None;
        drive.run(30.0, |d| {
            assert!(!body(d, me).overlaps(&body(d, player)), "{fps} fps");
            if d.front(me).y < 0.0 && crossed.is_none() {
                crossed = Some(light(d));
            }
        });
        assert!(matches!(crossed, Some(Green)), "{fps} fps：{crossed:?}");
    }
}

#[test]
fn a_stopped_car_is_held_up_by_the_nearest_thing_in_its_stopping_distance() {
    // 停著的車前面 near 公尺站著兩個人（生成的先後兩種都試）：算最近的那一個；離得遠、不是因為它才停的不算
    for nearest_first in [true, false] {
        for (distances, held) in [([2.0, 2.8], true), ([8.0, 9.0], false)] {
            let mut drive = TestDrive::new(straight_road(false), no_signals(), 60.0);
            let me = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 100.0, 0.0);
            let front = drive.front(me);
            let mut order = distances;
            if !nearest_first {
                order.reverse();
            }
            let people = order.map(|ahead| {
                let person = (
                    Transform::from_xyz(front.x, 0.9, front.y - ahead - 0.25),
                    Collider::capsule_y(0.55, 0.25),
                    KinematicCharacterController::default(),
                );
                (ahead, drive.world.spawn(person).id())
            });
            drive.step();
            let nearest = people.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
            let by = drive.driver(me).blocked.map(|(entity, _)| entity);
            assert_eq!(by, held.then_some(nearest), "{order:?}");
        }
    }
}

#[test]
fn waiting_starts_over_behind_something_else_and_at_a_red_light() {
    // 已經等了 1.9 秒：擋著的換成別的東西，或前面是紅燈，都從頭再等 2 秒才繞
    let waited = |signal: bool, blocker: Option<Entity>| {
        let network = if signal {
            signal_ahead(Red)
        } else {
            no_signals()
        };
        let mut drive = TestDrive::new(straight_road(signal), network, 60.0);
        let parked = drive.parked(VehicleType::Car, Vec2::new(1.75, 5.0), Vec2::NEG_Y);
        let npc = NpcVehicle {
            blocked: Some((blocker.unwrap_or(parked), 1.9)),
            ..NpcVehicle::new(1, None)
        };
        // 停在它後面 3 m
        let me = drive.npc(VehicleType::Car, npc, 600.0 - 12.0, 0.0);
        let mut seconds = 0.0;
        let dt = drive.dt();
        drive.run(20.0, |d| {
            let red = signal && d.world.resource::<SignalNetwork>().light(0, 0) != Green;
            if !red && d.driver(me).track == Track::Strip(1) {
                seconds += dt;
            }
        });
        seconds
    };
    assert!((waited(false, None) - 0.1).abs() < 0.05);
    let same = waited(false, Some(Entity::PLACEHOLDER));
    assert!((same - 2.0).abs() < 0.05, "換了東西：{same}");
    let red = waited(true, None);
    assert!((red - 2.0).abs() < 0.05, "紅燈：{red}");
}

#[test]
fn npc_bus_goes_round_a_parked_car_without_climbing_the_kerb() {
    // 公車長 8 m：離障礙 7.5 m 停下，車尾甩出車行道不到 30 cm，也不碰到它
    for fps in FRAME_RATES {
        for lane in [0, 1] {
            let mut drive = TestDrive::new(straight_road(false), no_signals(), fps);
            let me = drive.npc(VehicleType::Bus, NpcVehicle::new(lane, None), 100.0, 11.0);
            let at = drive.front(me) + Vec2::new(0.0, -60.0);
            let parked = drive.parked(VehicleType::Car, at, Vec2::NEG_Y);
            let (mut nearest, mut widest) = (f32::INFINITY, 0.0_f32);
            drive.run(30.0, |d| {
                if d.speed(me) < STANDSTILL {
                    nearest = nearest.min(d.front(me).y - at.y - 2.0);
                }
                assert!(!body(d, me).overlaps(&body(d, parked)), "{fps} {lane}");
                for corner in body(d, me).corners() {
                    widest = widest.max(corner.x.abs());
                }
            });
            assert!((nearest - 7.5).abs() < 0.1, "{fps} {lane}：停在 {nearest}");
            assert!(widest < 3.5 + 0.3, "{fps} {lane}：車角伸到 {widest}");
            assert!(drive.front(me).y < at.y - 50.0, "{fps} {lane}：沒過去");
        }
    }
}

#[test]
fn a_car_held_up_pulls_out_between_the_cars_going_past() {
    // 停在障礙後面，隔壁那一線每 4 秒開過去一台：從兩台中間出去，不用等到整條路都空
    const EVERY: f32 = 4.0;
    for kind in [VehicleType::Car, VehicleType::Bus] {
        for lane in [0, 1] {
            let mut drive = TestDrive::new(straight_road(false), no_signals(), 60.0);
            let me = drive.npc(kind, NpcVehicle::new(lane, None), 400.0, 0.0);
            let at = drive.front(me) - Vec2::new(0.0, obstacle_gap(kind) + 2.0);
            drive.parked(VehicleType::Car, at, Vec2::NEG_Y);
            let passing = |d: &mut TestDrive, along: f32| {
                d.npc(
                    VehicleType::Car,
                    NpcVehicle::new(1 - lane, None),
                    along,
                    11.0,
                )
            };
            let mut cars: Vec<Entity> = (1_u8..10)
                .map(|k| passing(&mut drive, 11.0 * EVERY * f32::from(k)))
                .collect();
            let (mut seconds, mut next, mut out) = (0.0, EVERY, None);
            let dt = drive.dt();
            drive.run(30.0, |d| {
                seconds += dt;
                if seconds >= next {
                    cars.push(passing(d, 0.0));
                    next += EVERY;
                }
                for &car in &cars {
                    assert!(!body(d, me).overlaps(&body(d, car)), "{kind:?} {lane}");
                }
                if d.driver(me).track == Track::Strip(1 - lane) {
                    out = out.or(Some(seconds));
                }
            });
            assert!(
                out.is_some_and(|out| out < 10.0),
                "{kind:?} {lane}：{out:?}"
            );
        }
    }
}

#[test]
fn npc_cars_do_not_go_round_each_other() {
    // 前面的 NPC 車停住了：排在它後面等，隔壁空著也不繞
    let mut drive = TestDrive::new(straight_road(false), no_signals(), 60.0);
    let stopped = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 150.0, 0.0);
    drive.world.get_mut::<Vehicle>(stopped).unwrap().max_speed = 0.001;
    let me = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 100.0, 10.0);
    drive.run(30.0, |_| ());
    assert_eq!(drive.driver(me).track, Track::Strip(1));
    assert!(drive.speed(me) < STANDSTILL);
}

#[test]
fn npc_car_prefers_the_left_way_round() {
    // 三線的中間那一線擋住了：左邊空著走左邊；左邊停著車才走右邊
    let layout = three_lanes();
    for (left_taken, lane) in [(false, 0), (true, 2)] {
        let mut drive = TestDrive::new(layout.clone(), no_signals(), 60.0);
        let me = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), 100.0, 14.0);
        let at = drive.front(me) + Vec2::new(0.0, -60.0);
        drive.parked(VehicleType::Car, at, Vec2::NEG_Y);
        if left_taken {
            drive.parked(VehicleType::Car, at - Vec2::X * 3.5, Vec2::NEG_Y);
        }
        drive.run(30.0, |_| ());
        assert_eq!(drive.driver(me).track, Track::Strip(lane));
        assert!(drive.front(me).y < at.y - 50.0);
    }
}
