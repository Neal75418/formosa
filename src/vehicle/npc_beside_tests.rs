//! 旁邊那一線有別的車時換車道、進路口：在西門町的車道網上，號誌照正式的時間走

use super::super::test_drive::{just_turned, no_signals, TestDrive};
use super::*;
use crate::world::Turn;
use TrafficLightState::{Green, Red};

fn body(drive: &TestDrive, car: Entity) -> Body {
    let world = &drive.world;
    let (transform, collider) = (world.get(car).unwrap(), world.get(car).unwrap());
    body_of(transform, collider, None, None).expect("在地上")
}

/// 路線上的每一條車道段：（路線, 車道段, 到底要做的轉向）
fn on_routes(layout: &MapLayout) -> Vec<(usize, usize, Turn)> {
    (0..layout.routes.len())
        .flat_map(|r| (0..layout.lanes.strips.len()).map(move |s| (r, s)))
        .filter_map(|(r, s)| Some((r, s, layout.routes[r].turn_at(s)?)))
        .collect()
}

/// 整張圖的號誌，第 strip 條車道段的第 stop 條停止線剛亮起 light
fn signals(
    layout: &MapLayout,
    strip: usize,
    stop: usize,
    light: TrafficLightState,
) -> SignalNetwork {
    let network = SignalNetwork::new(layout.signal_sites(), 1);
    let line = layout.lanes.strips[strip].stops[stop];
    let group = network.sites()[line.site].approaches[line.approach].group;
    just_turned(network, line.site, group, light)
}

/// cars 開過路口的記進 through：已經在另一條路上（開場都還沒進路口）
fn note_past_junction(drive: &TestDrive, cars: &[Entity], through: &mut [bool]) {
    let lanes = &drive.world.resource::<MapLayout>().lanes;
    for (&car, through) in cars.iter().zip(through) {
        if let Track::Link(link) = drive.driver(car).track {
            let path = &lanes.links[link].path;
            *through |= path.project(drive.pose(car).0).0 > path.length() - 1.0;
        }
    }
}

#[test]
fn a_bus_and_the_car_beside_it_do_not_turn_together() {
    // 並排的兩線都照路線走，一台是公車：公車的車頭車尾會掃進隔壁，要一台一台進路口
    let layout = ximending_layout();
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let lane = &layout.lanes.strips[strip];
        let Some(right) = lane.right.filter(|_| turn != Turn::Straight) else {
            continue;
        };
        let stop = lane.stops.len() - 1;
        let end = lane.path.length();
        for (bus, car) in [(strip, right), (right, strip)] {
            // 兩台車頭都停在線前、綠燈剛亮；或前後差一點，一起開過來
            for (bus_at, car_at, speed) in [
                (end - 5.0, end - 3.0, 0.0),
                (end - 32.0, end - 30.0, 8.0),
                (end - 28.0, end - 30.0, 8.0),
                (end - 30.0, end - 30.0, 8.0),
            ] {
                let network = signals(&layout, strip, stop, Green);
                let mut drive = TestDrive::new(layout.clone(), network, 60.0);
                let npc = |strip| NpcVehicle::new(strip, Some(route));
                let bus = drive.npc(VehicleType::Bus, npc(bus), bus_at, speed);
                let car = drive.npc(VehicleType::Car, npc(car), car_at, speed);
                let what = format!("{} {strip} {turn:?} {bus_at}", layout.routes[route].name);
                let mut left = [false; 2];
                drive.run(45.0, |d| {
                    assert!(!body(d, bus).overlaps(&body(d, car)), "{what}：撞在一起");
                    for (left, car) in left.iter_mut().zip([bus, car]) {
                        *left |= matches!(d.driver(car).track, Track::Link(_));
                    }
                });
                assert_eq!(left, [true; 2], "{what}：沒開進路口");
                tried += 1;
            }
        }
    }
    assert!(tried >= 40, "{tried}");
}

#[test]
fn two_cars_turning_into_the_same_lane_go_one_after_the_other() {
    // 並排的兩線轉完到同一線：車頭都在線前、差不到一台車的長度，綠燈一起走，要一台一台轉過去
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let lane = &lanes.strips[strip];
        let to = |i: usize| Some(lanes.links[lanes.next_link(i, Some(turn))?].to);
        let Some(right) = lane.right.filter(|&right| to(right) == to(strip)) else {
            continue;
        };
        for (left_back, right_back) in [(0.0, 0.0), (2.0, 0.0), (0.0, 2.0), (4.0, 0.0), (0.0, 4.0)]
        {
            let network = signals(&layout, strip, lane.stops.len() - 1, Green);
            let mut drive = TestDrive::new(layout.clone(), network, 60.0);
            let cars = [(strip, left_back), (right, right_back)].map(|(strip, back)| {
                let at = lanes.strips[strip].path.length() - 3.0 - back;
                let npc = NpcVehicle::new(strip, Some(route));
                drive.npc(VehicleType::Car, npc, at, 0.0)
            });
            let what = format!("{} {strip} {turn:?} {left_back}", layout.routes[route].name);
            let mut through = [false; 2];
            drive.run(30.0, |d| {
                let (a, b) = (body(d, cars[0]), body(d, cars[1]));
                assert!(!a.overlaps(&b), "{what}：擦到了");
                note_past_junction(d, &cars, &mut through);
            });
            assert_eq!(through, [true; 2], "{what}：沒開過路口");
            tried += 1;
        }
    }
    assert!(tried >= 20, "{tried}");
}

#[test]
fn vehicles_abreast_on_every_lane_turn_without_touching() {
    // 並排的每一線各一台，左邊那台先進路口：後面的要看得到它還在路口裡，等它轉開
    let layout = without_signals();
    let lanes = &layout.lanes;
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        if lanes.strips[strip].left.is_some() || turn == Turn::Straight {
            continue;
        }
        let abreast: Vec<usize> =
            std::iter::successors(Some(strip), |&i| lanes.strips[i].right).collect();
        for kind in [VehicleType::Car, VehicleType::Bus] {
            for first_back in [0.0, 2.0] {
                let mut drive = TestDrive::new(layout.clone(), no_signals(), 60.0);
                let cars: Vec<Entity> = abreast
                    .iter()
                    .map(|&i| {
                        let nose = 1.0 + if i == strip { first_back } else { 4.0 };
                        let at = lanes.strips[i].path.length() - npc_chassis(kind).0.z / 2.0 - nose;
                        drive.npc(kind, NpcVehicle::new(i, Some(route)), at, 0.0)
                    })
                    .collect();
                let what = format!("{} {strip} {turn:?} {kind:?}", layout.routes[route].name);
                let mut through = vec![false; cars.len()];
                drive.run(45.0, |d| {
                    note_past_junction(d, &cars, &mut through);
                    let bodies: Vec<Body> = cars.iter().map(|&car| body(d, car)).collect();
                    for (i, me) in bodies.iter().enumerate() {
                        let touching = bodies[i + 1..].iter().any(|other| me.overlaps(other));
                        assert!(!touching, "{what} {first_back}：擦到了");
                    }
                });
                assert!(through.iter().all(|&t| t), "{what}：沒開過路口 {through:?}");
                tried += usize::from(cars.len() > 1);
            }
        }
    }
    assert!(tried >= 40, "{tried}");
}

/// 把一台停著的車放在第 strip 條車道段轉 turn 的路口裡、過了停止線 past 公尺的地方，
/// kind 的車停在它後面：（擋路的, 停在後面的）
fn held_up(
    drive: &mut TestDrive,
    (route, strip, turn): (usize, usize, Turn),
    past: f32,
    kind: VehicleType,
) -> (Entity, Entity) {
    let lanes = drive.world.resource::<MapLayout>().lanes.clone();
    let link = lanes.next_link(strip, Some(turn)).unwrap();
    let on = lanes.links[link].path.at(past);
    let blocker = drive.parked(VehicleType::Car, on.pos, on.heading);
    let behind = 2.0 + obstacle_gap(kind) + npc_chassis(kind).0.z / 2.0;
    let at = lanes.strips[strip].path.length() + past - behind;
    let npc = NpcVehicle::new(strip, Some(route));
    (blocker, drive.npc(kind, npc, at, 0.0))
}

/// 一分鐘內 car 有沒有開過路口
fn gets_through(drive: &mut TestDrive, car: Entity) -> bool {
    let mut through = [false];
    drive.run(60.0, |d| note_past_junction(d, &[car], &mut through));
    through[0]
}

#[test]
fn a_clear_lane_does_not_wait_for_a_car_held_up_beside_it() {
    // 隔壁那台停在路口裡不會走的東西後面，一直都比我前面：我這一線開得過去就過去，不等它
    let layout = without_signals();
    let lanes = &layout.lanes;
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        for beside in lanes.abreast(strip).filter(|&i| i != strip) {
            let come = |with: bool| {
                let mut drive = TestDrive::new(layout.clone(), no_signals(), 30.0);
                let (_, other) = held_up(&mut drive, (route, strip, turn), 6.0, VehicleType::Car);
                if !with {
                    drive.world.despawn(other);
                }
                let at = (lanes.strips[beside].path.length() - 25.0).max(0.0);
                let npc = NpcVehicle::new(beside, Some(route));
                let me = drive.npc(VehicleType::Car, npc, at, 5.0);
                gets_through(&mut drive, me)
            };
            // 擋路的車也擋住這一線的不算
            if come(false) {
                let name = &layout.routes[route].name;
                assert!(come(true), "{name} {beside}：一直等 {strip} 上的車");
                tried += 1;
            }
        }
    }
    assert!(tried >= 40, "{tried}");
}

#[test]
fn a_car_going_round_something_and_the_bus_letting_it_go_first_do_not_wait_for_each_other() {
    // 汽車繞過停止線邊的障礙，換到一半被旁邊的公車擋住；公車停在線前，等開得比較前面的汽車先走
    let layout = without_signals();
    let lanes = &layout.lanes;
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        for beside in lanes.abreast(strip).filter(|&i| i != strip) {
            for back in [25.0, 32.0] {
                let at = lanes.strips[beside].path.length() - back;
                if at < 0.0 {
                    continue;
                }
                let mut drive = TestDrive::new(layout.clone(), no_signals(), 30.0);
                let (blocker, car) =
                    held_up(&mut drive, (route, strip, turn), 0.0, VehicleType::Car);
                let npc = NpcVehicle::new(beside, Some(route));
                let bus = drive.npc(VehicleType::Bus, npc, at, 5.0);
                drive.run(20.0, |_| ());
                // 擋路的車走了，兩台都要開得走
                drive.world.despawn(blocker);
                let before = [car, bus].map(|car| drive.pose(car).0);
                drive.run(20.0, |_| ());
                for (car, before) in [car, bus].into_iter().zip(before) {
                    let moved = drive.pose(car).0.distance(before);
                    let name = &layout.routes[route].name;
                    assert!(moved > 10.0, "{name} {strip}、{beside} {back}：卡住了");
                }
                tried += 1;
            }
        }
    }
    assert!(tried >= 100, "{tried}");
}

#[test]
fn a_bus_going_round_something_does_not_swing_its_tail_into_a_car_pulling_up_beside_it() {
    // 公車往一邊繞出去，車尾會甩進另一邊那一線；那一線上正好有一台開過來，會停在公車旁邊
    let layout = without_signals();
    let lanes = &layout.lanes;
    let mut went = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let lane = &lanes.strips[strip];
        for beside in [lane.left, lane.right].into_iter().flatten() {
            let at = lanes.strips[beside].path.length() - 45.0;
            if at < 0.0 {
                continue;
            }
            for past in [4.0, 8.0] {
                let mut drive = TestDrive::new(layout.clone(), no_signals(), 60.0);
                let (_, bus) = held_up(&mut drive, (route, strip, turn), past, VehicleType::Bus);
                let npc = NpcVehicle::new(beside, Some(route));
                let car = drive.npc(VehicleType::Car, npc, at, 11.0);
                let name = &layout.routes[route].name;
                let mut going = false;
                drive.run(20.0, |d| {
                    let hit = body(d, bus).overlaps(&body(d, car));
                    assert!(!hit, "{name} {strip}、{beside} {past}：掃到了");
                    going |= matches!(d.driver(bus).track, Track::Change { .. });
                });
                went += u32::from(going);
            }
        }
    }
    // 多數擺法繞不出去，有繞的才算
    assert!(went >= 20, "{went}");
}

#[test]
fn a_car_boxed_in_slows_down_to_get_into_its_turning_lane() {
    // 這一線到底做不到路線要的轉向，能轉的那一線上有一台並排、一樣快：慢下來讓它先走，再換過去
    let layout = ximending_layout();
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let lanes = &layout.lanes;
        let can = lanes
            .links
            .iter()
            .any(|link| link.from == strip && link.turn == turn);
        let Some(to) = lanes.lane_toward(strip, turn).filter(|_| !can) else {
            continue;
        };
        for beside in [-3.0, 0.0, 3.0] {
            let network = SignalNetwork::new(layout.signal_sites(), 1);
            let mut drive = TestDrive::new(layout.clone(), network, 60.0);
            let me = NpcVehicle::new(strip, Some(route));
            let me = drive.npc(VehicleType::Car, me, 5.0, 6.0);
            let other = NpcVehicle::new(to, None);
            let other = drive.npc(VehicleType::Car, other, 5.0 + beside, 6.0);
            let what = format!("{} {strip}→{to} {beside}", layout.routes[route].name);
            let mut taken = None;
            drive.run(60.0, |d| {
                assert!(!body(d, me).overlaps(&body(d, other)), "{what}：撞在一起");
                if let (None, Track::Link(link)) = (taken, &d.driver(me).track) {
                    taken = Some(layout.lanes.links[*link].turn);
                }
            });
            assert_eq!(taken, Some(turn), "{what}");
            tried += 1;
        }
    }
    assert!(tried >= 6, "{tried}");
}

#[test]
fn a_car_too_close_to_the_stop_line_does_not_squeeze_into_its_turning_lane() {
    // 停著，路線要換到隔壁，離停止線只夠用 3 m 的半徑硬擠：不換。差不多同樣遠、夠用 5 m 的半徑就換
    let layout = ximending_layout();
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let Some(to) = layout.lanes.lane_toward(strip, turn) else {
            continue;
        };
        // 連換兩線的要留更多距離，不在這裡看
        if layout.lanes.lane_toward(to, turn).is_some() {
            continue;
        }
        let lane = &layout.lanes.strips[strip];
        let line = lane.stops[lane.stops.len() - 1];
        for (radius, changes) in [(3.0, false), (5.0, true)] {
            let room = change_length(lane.across.1 - lane.across.0, radius) + 0.3;
            let mut drive = TestDrive::new(
                layout.clone(),
                SignalNetwork::new(layout.signal_sites(), 1),
                60.0,
            );
            let npc = NpcVehicle::new(strip, Some(route));
            let at = line.at - STOP_AIM_BEFORE_LINE - 2.0 - room;
            let car = drive.npc(VehicleType::Car, npc, at, 0.0);
            drive.step();
            let changed = matches!(drive.driver(car).track, Track::Change { .. });
            assert_eq!(changed, changes, "{strip} → {to}，半徑 {radius}");
            tried += 1;
        }
    }
    assert!(tried >= 4, "{tried}");
}

#[test]
fn a_car_going_round_something_prefers_the_lane_its_route_needs() {
    // 三線的中間那一線擋住了，路線接著要用右邊那一線：左右都空著也走右邊
    let layout = without_signals();
    let lanes = &layout.lanes;
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let lane = &lanes.strips[strip];
        let (Some(_), Some(right)) = (lane.left, lane.right) else {
            continue;
        };
        if lanes.lane_toward(strip, turn) != Some(right) || lane.path.length() < 50.0 {
            continue;
        }
        let mut drive = TestDrive::new(layout.clone(), no_signals(), 60.0);
        // 車頭離停著的車 3 m：路線要換的 5 m 半徑出不去，要等 2 秒再繞
        let me = drive.npc(
            VehicleType::Car,
            NpcVehicle::new(strip, Some(route)),
            15.0,
            0.0,
        );
        let on = lane.path.at(22.0);
        drive.parked(VehicleType::Car, on.pos, on.heading);
        let mut to = None;
        drive.run(4.0, |d| {
            if let (None, Track::Change { to: lane, .. }) = (to, &d.driver(me).track) {
                to = Some(*lane);
            }
        });
        assert_eq!(to, Some(right), "{} {strip}", layout.routes[route].name);
        tried += 1;
    }
    assert!(tried > 0);
}

#[test]
fn a_car_going_round_something_does_not_save_room_for_its_next_lane_change() {
    // 路線還要連換兩線，這裡只夠換一線：為了路線不換；停在障礙後面就先換過去，不等
    let layout = without_signals();
    let lanes = &layout.lanes;
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let lane = &lanes.strips[strip];
        let twice = lanes
            .lane_toward(strip, turn)
            .and_then(|to| lanes.lane_toward(to, turn));
        if twice.is_none() || lane.path.length() < 50.0 {
            continue;
        }
        for (blocked, changes) in [(false, false), (true, true)] {
            let mut drive = TestDrive::new(layout.clone(), no_signals(), 60.0);
            let at = lane.path.length() - 14.0;
            let car = drive.npc(VehicleType::Car, NpcVehicle::new(strip, None), at, 0.0);
            let on = lane.path.at(at + 7.0);
            let what = drive.parked(VehicleType::Car, on.pos, on.heading);
            if !blocked {
                drive.world.despawn(what);
            }
            drive.world.get_mut::<NpcVehicle>(car).unwrap().route = Some(route);
            let mut changed = false;
            drive.run(3.0, |d| {
                changed |= matches!(d.driver(car).track, Track::Change { .. });
            });
            let name = &layout.routes[route].name;
            assert_eq!(changed, changes, "{name} {strip}，前面有障礙 {blocked}");
            tried += 1;
        }
    }
    assert!(tried >= 2, "{tried}");
}

#[test]
fn a_car_changing_lanes_counts_as_driving_along_in_the_lane_it_is_heading_for() {
    let lanes = ximending_layout().lanes;
    let (left, right) = (0..lanes.strips.len())
        .find_map(|i| Some((i, lanes.strips[i].right?)))
        .unwrap();
    let on = lanes.strips[left].path.at(20.0);
    let there = lanes.strips[right].path.at(20.0);
    let user = |changing_to| RoadUser {
        entity: Entity::PLACEHOLDER,
        body: Body {
            pos: on.pos,
            heading: on.heading,
            half: Vec2::new(1.0, 2.0),
            velocity: on.heading * 8.0,
        },
        npc: Some(Heading {
            changing_to,
            entering: None,
        }),
    };
    let taken: Vec<Body> = user(Some(right)).takes(&lanes).collect();
    assert_eq!(taken.len(), 2);
    assert_eq!(taken[0], user(None).body);
    assert!(taken[1].pos.distance(there.pos) < 0.01);
    assert!(taken[1].velocity.distance(there.heading * 8.0) < 0.01);
    assert_eq!(user(None).takes(&lanes).count(), 1);
}

#[test]
fn a_car_waiting_at_a_stop_line_does_not_change_lanes_over_it() {
    // 紅燈前停著、路線要換到隔壁：換過去會開過停止線，要等綠燈過了線再換
    let layout = ximending_layout();
    let mut tried = 0;
    for (route, strip, turn) in on_routes(&layout) {
        let lane = &layout.lanes.strips[strip];
        if layout.lanes.lane_toward(strip, turn).is_none() {
            continue;
        }
        for (k, line) in lane.stops.iter().enumerate() {
            // 路口的停止線在車道段的盡頭，本來就換不過去
            if line.at > lane.path.length() - 20.0 {
                continue;
            }
            for past in [-1.0, 1.0] {
                let network = signals(&layout, strip, k, Red);
                let mut drive = TestDrive::new(layout.clone(), network, 60.0);
                let npc = NpcVehicle {
                    held_line: Some((line.site, line.approach)),
                    ..NpcVehicle::new(strip, Some(route))
                };
                let car = drive.npc(VehicleType::Car, npc, line.at - 2.0 + past, 0.0);
                let start = drive.front(car);
                drive.run(8.0, |_| ());
                let moved = drive.front(car).distance(start);
                assert!(moved < 0.3, "{strip} 線 {k}：等紅燈時往前開了 {moved} m");
                tried += 1;
            }
        }
    }
    assert!(tried >= 2, "{tried}");
}

#[test]
fn a_turning_car_does_not_drive_through_what_stands_beside_the_turn() {
    // 轉彎途中，長的車中心已經落到我後面，車頭還伸在我前面。公車停在轉彎前、轉彎後那條路的每一線上，
    // 車頭從離路口 6 m 到伸進路口 12 m。我從路口前 12 m 開過來，或已經停在路口邊、和它並排：
    // 都要停在它前面，或從旁邊過去，不能穿過它
    let layout = without_signals();
    let lanes = &layout.lanes;
    let (mut tried, mut waited) = (0, 0);
    for (route, strip, turn) in on_routes(&layout) {
        let Some(link) = lanes
            .next_link(strip, Some(turn))
            .filter(|_| turn != Turn::Straight)
        else {
            continue;
        };
        let to = lanes.links[link].to;
        let end = |i: usize| (i, lanes.strips[i].path.length());
        let places = lanes
            .abreast(strip)
            .map(end)
            .chain(lanes.abreast(to).map(|i| (i, 0.0)));
        let noses = [-6.0, -3.0, 0.0, 3.0, 6.0, 7.75, 8.0, 9.0, 10.0, 12.0];
        for (lane, edge) in places {
            for (nose, (back, speed)) in noses
                .into_iter()
                .flat_map(|nose| [(nose, (12.0, 5.0)), (nose, (0.0, 0.0))])
            {
                let mut drive = TestDrive::new(layout.clone(), no_signals(), 60.0);
                let begin = lanes.strips[strip].path.length() - back;
                let npc = NpcVehicle::new(strip, Some(route));
                let me = drive.npc(VehicleType::Car, npc, begin.max(0.0), speed);
                let on = lanes.strips[lane].path.at(edge + nose - 4.0);
                let bus = drive.parked(VehicleType::Bus, on.pos, on.heading);
                if body(&drive, me).overlaps(&body(&drive, bus)) {
                    continue;
                }
                let name = &layout.routes[route].name;
                drive.run(15.0, |d| {
                    assert!(
                        !body(d, me).overlaps(&body(d, bus)),
                        "{name} {strip} {turn:?}：從 {back} m 前開，穿過第 {lane} 線上 {nose} 的公車"
                    );
                });
                waited += u32::from(drive.speed(me) < STANDSTILL);
                tried += 1;
            }
        }
    }
    assert!(tried >= 100 && waited > 0, "{tried} 種，停下 {waited}");
}
