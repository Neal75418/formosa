//! 開車測試的共用工具：不開視窗、不用物理，照遊戲的順序跑號誌、NPC 車的 AI 與運動

use std::time::Duration;

use bevy::ecs::schedule::ExecutorKind;
use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::npc_ai::{npc_vehicle_ai, npc_vehicle_motion_system};
use super::{
    npc_chassis, rest_pose, NpcVehicle, SignalNetwork, TrafficLightState, Vehicle, VehicleConfig,
    VehiclePreset, VehicleType,
};
use crate::core::math::look_rotation_y_flat;
use crate::core::{WeatherState, WeatherType};
use crate::world::{
    ximending_layout, Approach, LaneNetwork, LanePath, LaneStop, LaneStrip, MapBounds, MapLayout,
    Side, SignalKind, SignalSite, ROAD_Y,
};

/// 每一種會影響開車的天氣（陰天和晴天一樣）
pub const WEATHERS: [WeatherType; 5] = [
    WeatherType::Clear,
    WeatherType::Rainy,
    WeatherType::Foggy,
    WeatherType::Stormy,
    WeatherType::Sandstorm,
];

/// 一條往北的路，兩線車道，中線在 x −1.75（索引 0）與 x 1.75（索引 1），從 z 600 開到 z −600，沒有路口。
/// 有 signal 時，兩線在 z 0 各有一條停止線，管它們的是第 0 個號誌點第 0 組（見 `signal_ahead`）
pub fn straight_road(signal: bool) -> MapLayout {
    let mut layout = ximending_layout();
    let lane = |x: f32, left, right| LaneStrip {
        segment: 0,
        heading: Side::North,
        across: (x - 1.75, x + 1.75),
        path: LanePath::line(Vec2::new(x, 600.0), Vec2::new(x, -600.0)),
        left,
        right,
        stops: if signal {
            vec![LaneStop {
                at: 600.0,
                site: 0,
                approach: 0,
            }]
        } else {
            Vec::new()
        },
        junction: None,
        open: true,
    };
    layout.lanes = LaneNetwork {
        strips: vec![lane(-1.75, None, Some(1)), lane(1.75, Some(0), None)],
        ..default()
    };
    layout.routes.clear();
    layout.bounds = MapBounds {
        min_x: -700.0,
        max_x: 700.0,
        min_z: -700.0,
        max_z: 700.0,
    };
    layout
}

/// `straight_road` 的號誌點剛亮起 light（一輪 24 秒：0～8 秒綠、8～11 秒黃、之後紅 13 秒）
pub fn signal_ahead(light: TrafficLightState) -> SignalNetwork {
    let site = SignalSite {
        kind: SignalKind::Junction,
        center: Vec2::new(0.0, -10.0),
        all_red: [1.0, 1.0],
        approaches: vec![Approach {
            group: 0,
            heading: Side::North,
            segment: 0,
            stop_at: 0.0,
            stop_spans: vec![(-3.5, 3.5)],
            head: Vec2::ZERO,
        }],
        zebras: Vec::new(),
        gaps: Vec::new(),
    };
    just_turned(SignalNetwork::new(vec![site], 0), 0, 0, light)
}

/// 讓 network 走到第 site 個號誌點第 group 組剛亮起 light 的時候
pub fn just_turned(
    mut network: SignalNetwork,
    site: usize,
    group: usize,
    light: TrafficLightState,
) -> SignalNetwork {
    // 先離開這個燈號，再走到它剛亮起；一輪不到 100 秒
    for wanted in [false, true] {
        for _ in 0..10_000 {
            if (network.light(site, group) == light) == wanted {
                break;
            }
            network.advance(0.01);
        }
    }
    assert_eq!(network.light(site, group), light);
    network
}

/// 沒有號誌的路網
pub fn no_signals() -> SignalNetwork {
    SignalNetwork::new(Vec::new(), 0)
}

/// 一個小世界，每呼叫一次 `step` 跑一幀
pub struct TestDrive {
    pub world: World,
    schedule: Schedule,
    dt: f32,
}

impl TestDrive {
    /// 每秒 fps 幀
    pub fn new(layout: MapLayout, network: SignalNetwork, fps: f32) -> Self {
        let mut world = World::new();
        world.insert_resource(layout.bounds.clone());
        world.insert_resource(layout);
        world.insert_resource(network);
        world.init_resource::<Time>();
        world.init_resource::<WeatherState>();
        world.init_resource::<VehicleConfig>();
        let mut schedule = Schedule::default();
        // 單執行緒：一圈幾千幀才跑得快
        schedule
            .set_executor_kind(ExecutorKind::SingleThreaded)
            .add_systems((npc_vehicle_ai, npc_vehicle_motion_system).chain());
        Self {
            world,
            schedule,
            dt: 1.0 / fps,
        }
    }

    /// 天氣最強的時候
    pub fn with_weather(mut self, weather_type: WeatherType) -> Self {
        self.world.insert_resource(WeatherState {
            weather_type,
            intensity: 1.0,
            ..default()
        });
        self
    }

    /// 放一台 NPC 車：在 npc 那條車道段上沿路 along 的地方（車身中心）、照車道的方向、車速 speed
    pub fn npc(&mut self, kind: VehicleType, npc: NpcVehicle, along: f32, speed: f32) -> Entity {
        let on = npc
            .track
            .path(&self.world.resource::<MapLayout>().lanes)
            .at(along);
        let car = self.parked(kind, on.pos, on.heading);
        self.world.entity_mut(car).insert(npc);
        self.set_speed(car, speed);
        car
    }

    /// 放一台沒有人開的車
    pub fn parked(&mut self, kind: VehicleType, pos: Vec2, heading: Vec2) -> Entity {
        let size = npc_chassis(kind).0;
        let half_height = rest_pose(kind).0;
        self.world
            .spawn((
                Transform::from_xyz(pos.x, ROAD_Y + half_height, pos.y)
                    .with_rotation(look_rotation_y_flat(Vec3::new(heading.x, 0.0, heading.y))),
                Collider::cuboid(size.x / 2.0, half_height, size.z / 2.0),
                VehiclePreset::for_type(kind).into_components(),
            ))
            .id()
    }

    /// 跑一幀
    pub fn step(&mut self) {
        self.world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(self.dt));
        self.world.resource_mut::<SignalNetwork>().advance(self.dt);
        self.schedule.run(&mut self.world);
    }

    /// 跑 seconds 秒，每一幀之後呼叫 each
    pub fn run(&mut self, seconds: f32, mut each: impl FnMut(&mut Self)) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frames = (seconds / self.dt).round() as usize;
        for _ in 0..frames {
            self.step();
            each(self);
        }
    }

    pub fn dt(&self) -> f32 {
        self.dt
    }

    pub fn speed(&self, car: Entity) -> f32 {
        self.world.get::<Vehicle>(car).unwrap().current_speed
    }

    pub fn set_speed(&mut self, car: Entity, speed: f32) {
        self.world.get_mut::<Vehicle>(car).unwrap().current_speed = speed;
    }

    /// 平面上的位置與車頭方向
    pub fn pose(&self, car: Entity) -> (Vec2, Vec2) {
        let transform = self.world.get::<Transform>(car).unwrap();
        let forward = transform.forward();
        (
            transform.translation.xz(),
            Vec2::new(forward.x, forward.z).normalize(),
        )
    }

    /// 車頭的位置
    pub fn front(&self, car: Entity) -> Vec2 {
        let (pos, heading) = self.pose(car);
        let kind = self.world.get::<Vehicle>(car).unwrap().vehicle_type;
        pos + heading * npc_chassis(kind).0.z / 2.0
    }

    pub fn driver(&self, car: Entity) -> &NpcVehicle {
        self.world.get::<NpcVehicle>(car).unwrap()
    }
}
