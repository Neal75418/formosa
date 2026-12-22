//! NPC 車在整張西門町裡跑：建築、號誌、開場的車由遊戲的啟動系統生成，加上物理，照正式的方式跑

use super::*;
use crate::world::{RoadAxis, Side, SignalSite};

/// 整張西門町、不開視窗：建築、號誌、開場的 NPC 車都由遊戲的啟動系統生成，
/// 每幀（1/fps 秒）跑號誌、物理、NPC 車的 AI 和運動
fn traffic_app(fps: f32) -> App {
    use bevy::time::TimeUpdateStrategy;
    use bevy_rapier3d::prelude::{NoUserData, RapierPhysicsPlugin};
    use std::time::Duration;

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::scene::ScenePlugin,
        TransformPlugin,
        RapierPhysicsPlugin::<NoUserData>::default(),
    ));
    crate::world::install_map(&mut app);
    app.init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_resource::<crate::world::FacadeTextures>()
        .init_resource::<WeatherState>()
        .init_resource::<VehicleConfig>()
        .insert_resource(SignalSeed(1))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            1.0 / fps,
        )))
        .add_systems(
            Startup,
            (
                crate::world::setup_world,
                crate::vehicle::setup_traffic_lights,
                crate::vehicle::spawn_signals.after(crate::vehicle::setup_traffic_lights),
                crate::vehicle::spawn_initial_traffic.after(crate::world::setup_world),
            ),
        )
        .add_systems(
            Update,
            (
                crate::vehicle::signal_control_system,
                npc_vehicle_ai,
                npc_vehicle_motion_system,
            )
                .chain(),
        );
    app.update();
    app
}

/// 開場的每一台 NPC 車和它的路線（`MapLayout::routes` 的索引），順序同 `INITIAL_TRAFFIC`
fn traffic_cars(app: &mut App, layout: &MapLayout) -> Vec<(&'static str, Entity, usize)> {
    let world = app.world_mut();
    let spawned: Vec<(Entity, usize)> = world
        .query::<(Entity, &NpcVehicle)>()
        .iter(world)
        .map(|(car, npc)| (car, npc.route.expect("照路線開")))
        .collect();
    assert_eq!(spawned.len(), INITIAL_TRAFFIC.len());
    INITIAL_TRAFFIC
        .iter()
        .map(|(name, ..)| {
            let (car, route) = spawned
                .iter()
                .find(|(_, route)| layout.routes[*route].name == *name)
                .unwrap_or_else(|| panic!("{name} 沒有車"));
            (*name, *car, *route)
        })
        .collect()
}

/// 最長的一次紅燈（秒）：路口每一組是一輪減掉自己的綠燈、黃燈，行人穿越的車那一組減掉車綠燈、黃燈
fn longest_red(network: &SignalNetwork) -> f32 {
    use crate::vehicle::{SignalController, CROSSING_CAR_GREEN, JUNCTION_GREEN, YELLOW};
    use crate::world::SignalKind;
    network
        .sites()
        .iter()
        .map(|site| {
            let cycle = SignalController::new(site.kind, site.all_red, 0.0).cycle();
            let green = match site.kind {
                SignalKind::Junction => JUNCTION_GREEN,
                SignalKind::Crossing | SignalKind::Midblock => CROSSING_CAR_GREEN,
            };
            cycle - green - YELLOW
        })
        .fold(0.0, f32::max)
}

/// 紅燈亮了多久之後還有車頭越過停止線，就算闖紅燈（秒）：黃燈時停不下的車過線，差一兩幀的餘裕
const RED_CROSSING_GRACE: f32 = 0.5;

/// 每一組現在是紅燈的話，從什麼時候開始紅（秒）
struct RedSince(Vec<[Option<f32>; 2]>);

impl RedSince {
    fn new(network: &SignalNetwork) -> Self {
        Self(vec![[None; 2]; network.sites().len()])
    }

    /// 第 now 秒的燈號
    fn update(&mut self, network: &SignalNetwork, now: f32) {
        for (site, groups) in self.0.iter_mut().enumerate() {
            for (group, since) in groups.iter_mut().enumerate() {
                *since = match network.light(site, group) {
                    TrafficLightState::Red => Some(since.unwrap_or(now)),
                    _ => None,
                };
            }
        }
    }
}

/// 車頭從 before 開到 after 時越過的停止線：從上游邊之前（距離不是負的）到之後、車頭朝那條線的行車方向
/// （倒車越線不算），越過時在那條路上（`on_the_road`）。回傳 (第幾個號誌點, 那一個方向)
fn stop_lines_crossed(
    network: &SignalNetwork,
    before: Vec2,
    after: Vec2,
    forward: Vec2,
) -> Vec<(usize, &crate::world::Approach)> {
    network
        .sites()
        .iter()
        .enumerate()
        .flat_map(|(site, signal)| signal.approaches.iter().map(move |a| (site, signal, a)))
        .filter(|(_, signal, a)| {
            let outward = a.heading.outward();
            forward.dot(outward) > 0.0
                && a.distance_to_stop(before) >= 0.0
                && a.distance_to_stop(after) < 0.0
                && on_the_road(signal, a.heading, after)
        })
        .map(|(site, _, a)| (site, a))
        .collect()
}

/// p（x 是世界 X、y 是世界 Z）的橫向座標落在這個號誌點 heading 那個軸向的路上：那個軸向的斑馬線
/// 橫跨整個路寬（人行道也算）。和 NPC 車找停止線用的停止線範圍分開算，偵測才不會跟著被驗的程式走
fn on_the_road(signal: &SignalSite, heading: Side, p: Vec2) -> bool {
    let (axis, across) = match heading {
        Side::North | Side::South => (RoadAxis::NorthSouth, p.x),
        Side::West | Side::East => (RoadAxis::EastWest, p.y),
    };
    signal
        .zebras
        .iter()
        .any(|zebra| zebra.axis == axis && (zebra.across.0..=zebra.across.1).contains(&across))
}

#[test]
fn stop_line_crossings_count_forward_cars_anywhere_on_the_road_but_not_reversing_ones() {
    let network = SignalNetwork::new(crate::world::ximending_layout().signal_sites(), 1);
    // 每一條停止線都看得到：每一段停止線範圍的中點都在偵測的路上
    for (site, signal) in network.sites().iter().enumerate() {
        for a in &signal.approaches {
            for &(from, to) in &a.stop_spans {
                let mid = f32::midpoint(from, to);
                let p = match a.heading {
                    Side::North | Side::South => Vec2::new(mid, a.stop_at),
                    Side::West | Side::East => Vec2::new(a.stop_at, mid),
                };
                assert!(
                    on_the_road(signal, a.heading, p),
                    "號誌點 {site} 往 {:?} 的停止線在偵測的路外",
                    a.heading
                );
            }
        }
    }
    // 雙向的南北向路口（第一個往北、往南都有來車的號誌點）
    let (site, signal) = network
        .sites()
        .iter()
        .enumerate()
        .find(|(_, s)| {
            [Side::North, Side::South]
                .iter()
                .all(|&h| s.approaches.iter().any(|a| a.heading == h))
        })
        .expect("有雙向的南北向號誌點");
    let toward = |heading: Side| {
        signal
            .approaches
            .iter()
            .find(|a| a.heading == heading)
            .expect("兩個方向都有")
    };
    let north = toward(Side::North);
    let mid_of = |a: &crate::world::Approach| f32::midpoint(a.stop_spans[0].0, a.stop_spans[0].1);
    let road = signal
        .zebras
        .iter()
        .find(|z| z.axis == RoadAxis::NorthSouth)
        .expect("有南北向的斑馬線")
        .across;
    let crossed = |x: f32, forward: Vec2| {
        // 往北越過往北那條停止線的上游邊
        stop_lines_crossed(
            &network,
            Vec2::new(x, north.stop_at + 0.1),
            Vec2::new(x, north.stop_at - 0.1),
            forward,
        )
        .iter()
        .any(|&(s, a)| s == site && a.heading == Side::North)
    };
    let ahead = Side::North.outward();
    // 自己那一半、對向那一半、人行道上都算；路外不算
    assert!(crossed(mid_of(north), ahead));
    assert!(crossed(mid_of(toward(Side::South)), ahead));
    assert!(crossed(road.0 + 0.1, ahead));
    assert!(!crossed(road.0 - 0.1, ahead));
    // 車頭朝南、倒車往北越線不算
    assert!(!crossed(mid_of(north), -ahead));
}

/// 三分鐘裡一台車的紀錄
struct Watch {
    name: &'static str,
    car: Entity,
    kind: VehicleType,
    route: usize,
    half: Vec2,
    /// 上一幀車身中心與車頭的位置
    last: (Vec2, Vec2),
    travelled: f32,
    /// 現在、最久一次連續停著幾幀
    still: (u32, u32),
    /// 車身的角離開車行道最遠幾公尺、在哪裡
    outside: (f32, Vec2),
    waited_at_a_light: bool,
}

/// 車身佔的地方
fn body(app: &App, car: Entity, half: Vec2) -> Body {
    let transform = app.world().get::<Transform>(car).unwrap();
    let forward = transform.forward();
    Body {
        pos: transform.translation.xz(),
        heading: Vec2::new(forward.x, forward.z).normalize(),
        half,
        velocity: Vec2::ZERO,
    }
}

/// 開場的每一台車，紀錄都是空的
fn watch_everyone(app: &mut App, layout: &MapLayout) -> Vec<Watch> {
    traffic_cars(app, layout)
        .into_iter()
        .map(|(name, car, route)| {
            let kind = app.world().get::<Vehicle>(car).unwrap().vehicle_type;
            let size = npc_chassis(kind).0;
            let half = Vec2::new(size.x, size.z) / 2.0;
            let at = body(app, car, half);
            Watch {
                name,
                car,
                kind,
                route,
                half,
                last: (at.pos, at.pos + at.heading * half.y),
                travelled: 0.0,
                still: (0, 0),
                outside: (0.0, Vec2::ZERO),
                waited_at_a_light: false,
            }
        })
        .collect()
}

impl Watch {
    /// 這一幀車開到 at：記下走了多遠、停了多久、車身離開車行道多遠
    fn record(&mut self, at: &Body, fps: f32, streets: &[Rect], npc: &NpcVehicle) {
        let step = at.pos.distance(self.last.0);
        self.last = (at.pos, at.pos + at.heading * self.half.y);
        self.travelled += step;
        // 每秒不到 0.5 m 算停著
        self.still.0 = if step * fps < 0.5 {
            self.still.0 + 1
        } else {
            0
        };
        self.still.1 = self.still.1.max(self.still.0);
        for corner in at.corners() {
            let off = distance_to(streets, corner);
            if off > self.outside.0 {
                self.outside = (off, corner);
            }
        }
        self.waited_at_a_light |= npc.held_line.is_some() && self.still.0 > 0;
    }

    /// 有在走、沒有停超過 stuck 秒、車身沒離開車行道、等過紅燈
    fn check(&self, fps: f32, stuck: f32) {
        let what = format!("{fps} fps：{}", self.name);
        #[allow(clippy::cast_precision_loss)]
        let still = self.still.1 as f32 / fps;
        let (off, corner) = self.outside;
        assert!(self.travelled > 800.0, "{what} 只走了 {} m", self.travelled);
        assert!(still < stuck, "{what} 連續停了 {still} 秒");
        // 公車長 8 m，換車道、轉彎時車頭車尾會甩出去一點
        let bus = self.kind == VehicleType::Bus;
        let allowed = if bus { 0.2 } else { 0.0 };
        assert!(off <= allowed, "{what} 離開車行道 {off} m（{corner}）");
        assert!(self.waited_at_a_light, "{what} 沒等過紅燈");
    }
}

/// 照 fps 跑三分鐘：每台車都有在走、沒有卡住、沒有離開自己的車道與路線、沒撞到別台、沒闖紅燈，也都等過紅燈
fn keeps_moving_and_stays_in_lane(fps: f32) {
    let mut app = traffic_app(fps);
    let layout = ximending_layout();
    let streets = carriageway(&layout);
    let mut cars = watch_everyone(&mut app, &layout);
    let mut red_since = RedSince::new(app.world().resource::<SignalNetwork>());
    let mut wrong: Vec<String> = Vec::new();
    let mut crossings = 0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frames = (180.0 * fps) as u32;
    for frame in 0..frames {
        app.update();
        #[allow(clippy::cast_precision_loss)]
        let now = frame as f32 / fps;
        let network = app.world().resource::<SignalNetwork>();
        red_since.update(network, now);
        let bodies: Vec<Body> = cars.iter().map(|w| body(&app, w.car, w.half)).collect();
        for (i, watch) in cars.iter_mut().enumerate() {
            let (name, at) = (watch.name, &bodies[i]);
            let mut report = |what: String| {
                wrong.push(format!("第 {now:.1} 秒 {name} 在 {:.1} {what}", at.pos));
            };
            let front = at.pos + at.heading * watch.half.y;
            for (site, approach) in stop_lines_crossed(network, watch.last.1, front, at.heading) {
                crossings += 1;
                let red = red_since.0[site][approach.group].map(|since| now - since);
                if red.is_some_and(|red| red > RED_CROSSING_GRACE) {
                    report(format!("闖紅燈（亮了 {red:.1?} 秒）"));
                }
            }
            if bodies[i + 1..].iter().any(|other| at.overlaps(other)) {
                report("和別台車撞在一起".to_string());
            }
            let npc = app.world().get::<NpcVehicle>(watch.car).unwrap();
            if let Track::Strip(strip) = npc.track {
                if layout.routes[watch.route].turn_at(strip).is_none() {
                    report("離開路線".to_string());
                }
            }
            watch.record(at, fps, &streets, npc);
        }
    }
    let first: Vec<&String> = wrong.iter().take(20).collect();
    assert_eq!(wrong.len(), 0, "{fps} fps：{first:#?}");
    // 最長的紅燈之外，再給前車起步、排在後面等的時間
    let stuck = longest_red(app.world().resource::<SignalNetwork>()) + 10.0;
    for watch in &cars {
        watch.check(fps, stuck);
    }
    // 闖紅燈的檢查要真的看得到車過線，不然一定空過
    assert!(
        crossings > 20,
        "{fps} fps：三分鐘只過了 {crossings} 條停止線"
    );
}

#[test]
fn npc_traffic_keeps_moving_and_stays_in_lane_at_60_fps() {
    keeps_moving_and_stays_in_lane(60.0);
}

#[test]
fn npc_traffic_keeps_moving_and_stays_in_lane_at_120_fps() {
    keeps_moving_and_stays_in_lane(120.0);
}

#[test]
fn a_parked_car_handed_to_physics_stays_at_the_same_height() {
    use bevy_rapier3d::prelude::{LockedAxes, RigidBody};
    // 玩家上車時車子改成動態剛體。碰撞體的底本來就貼著地面，所以高度不變：不會彈起、也不會下沉
    let mut app = traffic_app(60.0);
    app.update();
    let world = app.world_mut();
    let parked: Vec<(Entity, VehicleType, f32)> = world
        .query_filtered::<(Entity, &Vehicle, &Transform), Without<NpcVehicle>>()
        .iter(world)
        .map(|(entity, vehicle, transform)| (entity, vehicle.vehicle_type, transform.translation.y))
        .collect();
    assert!(parked.len() >= 2, "路邊只有 {} 台車", parked.len());
    for (car, ..) in &parked {
        world.entity_mut(*car).insert((
            VehiclePhysicsMode::Dynamic,
            RigidBody::Dynamic,
            Velocity::zero(),
            LockedAxes::ROTATION_LOCKED_X | LockedAxes::ROTATION_LOCKED_Z,
        ));
    }
    for _ in 0..120 {
        app.update();
    }
    for (car, kind, before) in parked {
        let after = app.world().get::<Transform>(car).unwrap().translation.y;
        assert!(
            (after - before).abs() < 0.03,
            "{kind:?} 停著時 {before}，交給物理兩秒後 {after}"
        );
    }
}

#[test]
fn updating_the_visuals_keeps_them_at_their_rest_height() {
    use bevy::ecs::system::RunSystemOnce;
    // 外觀每幀重設位置時要回到停放的高度，不是車身中心
    let mut world = World::new();
    let car = world.spawn(VehiclePreset::car().into_components()).id();
    let visual = world
        .spawn((
            VehicleVisualRoot { rest_y: -0.1 },
            Transform::from_xyz(0.3, 0.7, 0.2),
            ChildOf(car),
        ))
        .id();
    world
        .run_system_once(crate::vehicle::systems::update_vehicle_visuals)
        .unwrap();
    assert_eq!(
        world.get::<Transform>(visual).unwrap().translation,
        Vec3::new(0.0, -0.1, 0.0)
    );
}
