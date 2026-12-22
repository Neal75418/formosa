//! 號誌燈頭：每個號誌點、每一個有車開進來的方向一支，燈號從號誌控制器讀

use bevy::prelude::*;
use bevy_rapier3d::prelude::*;

use super::{SignalNetwork, SignalSeed};
use crate::world::{Approach, MapLayout, RoadsideFixture};

// ============================================================================
// 燈號與燈頭
// ============================================================================

/// 燈號
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TrafficLightState {
    Red,
    Yellow,
    #[default]
    Green,
}

/// 燈頭屬於哪個號誌點（`SignalNetwork::sites` 的索引）的哪一組
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalHead {
    pub site: usize,
    pub group: usize,
}

/// 燈泡是紅、黃、綠哪一顆
#[derive(Component)]
pub struct TrafficLightBulb {
    pub light_type: TrafficLightState,
}

/// 燈頭共用的 mesh 與材質
#[derive(Resource)]
pub struct TrafficLightVisuals {
    pub pole_mesh: Handle<Mesh>,
    pub pole_material: Handle<StandardMaterial>,
    pub box_mesh: Handle<Mesh>,
    pub box_material: Handle<StandardMaterial>,
    pub bulb_mesh: Handle<Mesh>,
    pub red_on_material: Handle<StandardMaterial>,
    pub red_off_material: Handle<StandardMaterial>,
    pub yellow_on_material: Handle<StandardMaterial>,
    pub yellow_off_material: Handle<StandardMaterial>,
    pub green_on_material: Handle<StandardMaterial>,
    pub green_off_material: Handle<StandardMaterial>,
}

impl TrafficLightVisuals {
    pub fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            pole_mesh: meshes.add(Cylinder::new(0.1, 4.0)),
            pole_material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.3, 0.3, 0.3),
                metallic: 0.8,
                perceptual_roughness: 0.6,
                ..default()
            }),
            box_mesh: meshes.add(Cuboid::new(0.5, 1.2, 0.3)),
            box_material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.15, 0.15, 0.15),
                metallic: 0.5,
                perceptual_roughness: 0.8,
                ..default()
            }),
            bulb_mesh: meshes.add(Sphere::new(0.12)),
            red_on_material: materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.0, 0.0),
                emissive: LinearRgba::new(15.0, 0.0, 0.0, 1.0),
                ..default()
            }),
            red_off_material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.3, 0.1, 0.1),
                ..default()
            }),
            yellow_on_material: materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.9, 0.0),
                emissive: LinearRgba::new(15.0, 13.0, 0.0, 1.0),
                ..default()
            }),
            yellow_off_material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.3, 0.27, 0.1),
                ..default()
            }),
            green_on_material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.0, 1.0, 0.0),
                emissive: LinearRgba::new(0.0, 15.0, 0.0, 1.0),
                ..default()
            }),
            green_off_material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.1, 0.3, 0.1),
                ..default()
            }),
        }
    }

    /// bulb_type 那一顆燈泡在燈號是 current_state 時的材質（亮或暗）
    pub fn get_bulb_material(
        &self,
        bulb_type: TrafficLightState,
        current_state: TrafficLightState,
    ) -> Handle<StandardMaterial> {
        let is_on = bulb_type == current_state;
        let (on, off) = match bulb_type {
            TrafficLightState::Red => (&self.red_on_material, &self.red_off_material),
            TrafficLightState::Yellow => (&self.yellow_on_material, &self.yellow_off_material),
            TrafficLightState::Green => (&self.green_on_material, &self.green_off_material),
        };
        (if is_on { on } else { off }).clone()
    }
}

// ============================================================================
// 號誌系統
// ============================================================================

/// 燈泡離燈箱中心的距離（燈箱厚 0.3，燈泡半徑 0.12，凸出燈箱正面一點）
const BULB_FORWARD: f32 = 0.16;

/// 紅、黃、綠三顆燈泡由上到下的高度
const BULB_HEIGHTS: [(TrafficLightState, f32); 3] = [
    (TrafficLightState::Red, 4.9),
    (TrafficLightState::Yellow, 4.5),
    (TrafficLightState::Green, 4.1),
];

/// 初始化燈頭共用的 mesh 與材質
pub fn setup_traffic_lights(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(TrafficLightVisuals::new(&mut meshes, &mut materials));
}

/// 生成全圖的號誌：每個號誌點一個控制器（放進 `SignalNetwork`），每個有車開進來的方向一支燈頭。
/// 要在 `setup_traffic_lights` 之後跑
pub fn spawn_signals(
    mut commands: Commands,
    visuals: Res<TrafficLightVisuals>,
    layout: Res<MapLayout>,
    seed: Res<SignalSeed>,
) {
    let network = SignalNetwork::new(layout.signal_sites(), seed.0);
    let mut heads = 0;
    for (site, signal) in network.sites().iter().enumerate() {
        for approach in &signal.approaches {
            let head = SignalHead {
                site,
                group: approach.group,
            };
            let state = network.light(site, approach.group);
            spawn_signal_head(&mut commands, &visuals, approach, head, state);
            heads += 1;
        }
    }
    info!(
        "🚦 已生成 {} 個號誌點（共 {heads} 支燈頭）",
        network.sites().len()
    );
    commands.insert_resource(network);
}

/// 一支燈頭：燈桿立在 approach 算好的位置，燈箱正面朝來車。碰撞照路燈的做法
fn spawn_signal_head(
    commands: &mut Commands,
    visuals: &TrafficLightVisuals,
    approach: &Approach,
    head: SignalHead,
    state: TrafficLightState,
) {
    // 本地 +Z 朝行車方向，所以 Bevy 的 forward（本地 −Z）指向來車，燈泡裝在本地 −Z 那一面
    let rotation = Quat::from_rotation_y(approach.heading.yaw());
    commands
        .spawn((
            Transform {
                translation: Vec3::new(approach.head.x, 0.0, approach.head.y),
                rotation,
                ..default()
            },
            Visibility::default(),
            Name::new("SignalHead"),
            head,
            Collider::cylinder(2.5, 0.15),
            RoadsideFixture,
            RigidBody::Fixed,
        ))
        .with_children(|parent| {
            parent.spawn((
                Mesh3d(visuals.pole_mesh.clone()),
                MeshMaterial3d(visuals.pole_material.clone()),
                Transform::from_xyz(0.0, 2.0, 0.0),
            ));
            parent.spawn((
                Mesh3d(visuals.box_mesh.clone()),
                MeshMaterial3d(visuals.box_material.clone()),
                Transform::from_xyz(0.0, 4.5, 0.0),
            ));
            for (light_type, height) in BULB_HEIGHTS {
                parent.spawn((
                    Mesh3d(visuals.bulb_mesh.clone()),
                    MeshMaterial3d(visuals.get_bulb_material(light_type, state)),
                    Transform::from_xyz(0.0, height, -BULB_FORWARD),
                    TrafficLightBulb { light_type },
                ));
            }
        });
}

/// 號誌系統：每個控制器往前走這一幀的時間；燈泡的亮暗和燈號不符的換材質
pub fn signal_control_system(
    time: Res<Time>,
    mut network: ResMut<SignalNetwork>,
    visuals: Res<TrafficLightVisuals>,
    heads: Query<(&SignalHead, &Children)>,
    mut bulbs: Query<(&TrafficLightBulb, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    network.advance(time.delta_secs());
    for (head, children) in &heads {
        let state = network.light(head.site, head.group);
        for child in children.iter() {
            if let Ok((bulb, mut material)) = bulbs.get_mut(child) {
                let wanted = visuals.get_bulb_material(bulb.light_type, state);
                // 只在不符時寫入，沒變的燈泡不觸發變更偵測
                if material.0 != wanted {
                    material.0 = wanted;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    /// 整張西門町的號誌，每幀 0.25 秒；跑過啟動與第一幀
    fn signal_app() -> App {
        let mut app = signal_app_without_control();
        app.add_systems(Update, signal_control_system);
        app.update();
        app
    }

    /// 同 `signal_app`，但沒有號誌系統、還沒跑任何一幀
    fn signal_app_without_control() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        crate::world::install_map(&mut app);
        app.init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(SignalSeed(3))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                250,
            )))
            .add_systems(
                Startup,
                (
                    setup_traffic_lights,
                    spawn_signals.after(setup_traffic_lights),
                ),
            );
        app
    }

    /// 每支燈頭：(哪一支, 屬於哪裡, 控制器給它那一組的燈號, 三顆燈泡的材質是不是照這個燈號亮暗)
    fn heads(app: &mut App) -> Vec<(Entity, SignalHead, TrafficLightState, bool)> {
        let world = app.world_mut();
        let mut bulbs = world.query::<(&TrafficLightBulb, &MeshMaterial3d<StandardMaterial>)>();
        let mut query = world.query::<(Entity, &SignalHead, &Children)>();
        let visuals = world.resource::<TrafficLightVisuals>();
        let network = world.resource::<SignalNetwork>();
        query
            .iter(world)
            .map(|(entity, head, children)| {
                let state = network.light(head.site, head.group);
                let lit: Vec<bool> = children
                    .iter()
                    .filter_map(|child| bulbs.get(world, child).ok())
                    .map(|(bulb, material)| {
                        material.0 == visuals.get_bulb_material(bulb.light_type, state)
                    })
                    .collect();
                (
                    entity,
                    *head,
                    state,
                    lit.len() == 3 && lit.iter().all(|ok| *ok),
                )
            })
            .collect()
    }

    #[test]
    fn every_head_shows_its_controllers_light_as_the_cycle_runs() {
        let mut app = signal_app();
        // 每支燈頭亮過哪幾種燈號：紅、黃、綠
        let mut seen: std::collections::HashMap<Entity, [bool; 3]> = default();
        // 跑 40 秒，比任何一輪（最長 30.5 秒）都長
        for _ in 0..160 {
            app.update();
            let now = heads(&mut app);
            for (entity, head, state, bulbs_match) in &now {
                assert!(bulbs_match, "{head:?} 的燈泡沒照 {state:?} 亮");
                let k = match state {
                    TrafficLightState::Red => 0,
                    TrafficLightState::Yellow => 1,
                    TrafficLightState::Green => 2,
                };
                seen.entry(*entity).or_default()[k] = true;
            }
        }
        // 39 支燈頭每一支都亮過紅、黃、綠
        assert_eq!(seen.len(), 39);
        for (entity, lights) in &seen {
            assert_eq!(*lights, [true; 3], "{entity:?}");
        }
    }

    /// 這一幀被寫過材質的燈泡數
    #[derive(Resource, Default)]
    struct WrittenBulbs(usize);

    fn count_written_bulbs(
        bulbs: Query<
            (),
            (
                With<TrafficLightBulb>,
                Changed<MeshMaterial3d<StandardMaterial>>,
            ),
        >,
        mut written: ResMut<WrittenBulbs>,
    ) {
        written.0 = bulbs.iter().count();
    }

    #[test]
    fn only_the_two_bulbs_that_change_are_written_when_a_head_changes_light() {
        // 換燈號時一顆燈泡變暗、一顆變亮；燈號沒換的燈頭一顆都不寫，不觸發變更偵測
        let mut app = signal_app();
        app.init_resource::<WrittenBulbs>()
            .add_systems(Update, count_written_bulbs.after(signal_control_system));
        // 計數系統第一次跑時，開場生出來的燈泡都算變過，不算
        app.update();
        let lights = |app: &mut App| -> std::collections::HashMap<Entity, TrafficLightState> {
            heads(app).into_iter().map(|h| (h.0, h.2)).collect()
        };
        let mut before = lights(&mut app);
        let mut switched_total = 0;
        for _ in 0..160 {
            app.update();
            let now = lights(&mut app);
            let switched = now.iter().filter(|(e, s)| before[*e] != **s).count();
            assert_eq!(app.world().resource::<WrittenBulbs>().0, 2 * switched);
            switched_total += switched;
            before = now;
        }
        assert!(switched_total > 0);
    }

    #[test]
    fn heads_start_with_their_controllers_light() {
        // 只跑啟動：號誌系統還沒動過，燈頭與燈泡就要照控制器開場的燈號
        let mut app = signal_app_without_control();
        app.update();
        let now = heads(&mut app);
        assert_eq!(now.len(), 39);
        for (_, head, state, bulbs_match) in &now {
            assert!(bulbs_match, "{head:?} 的燈泡沒照 {state:?} 亮");
        }
        // 種子讓各路口從不同的相位開始：開場就有綠燈也有紅燈
        assert!(now.iter().any(|h| h.2 == TrafficLightState::Green));
        assert!(now.iter().any(|h| h.2 == TrafficLightState::Red));
    }

    #[test]
    fn the_game_picks_a_different_signal_seed_on_every_start() {
        let seed = || {
            let mut app = App::new();
            app.add_plugins(crate::vehicle::VehiclePlugin);
            *app.world().resource::<SignalSeed>()
        };
        assert_ne!(seed(), seed());
    }

    #[test]
    fn heads_are_solid_like_lampposts() {
        // 燈桿和路燈一樣：固定的圓柱碰撞體（半徑 0.15、半高 2.5），避障射線不看它
        let mut app = signal_app();
        let world = app.world_mut();
        let mut query = world
            .query_filtered::<(&Collider, &RigidBody), (With<SignalHead>, With<RoadsideFixture>)>();
        let mut count = 0;
        for (collider, body) in query.iter(world) {
            let cylinder = collider.as_cylinder().expect("燈桿是圓柱");
            assert_eq!((cylinder.half_height(), cylinder.radius()), (2.5, 0.15));
            assert_eq!(*body, RigidBody::Fixed);
            count += 1;
        }
        assert_eq!(count, 39);
    }

    #[test]
    fn heads_face_oncoming_cars_with_their_bulbs() {
        let mut app = signal_app();
        let world = app.world_mut();
        let network = world.resource::<SignalNetwork>().clone();
        let mut query = world.query::<(&SignalHead, &Transform, &Children)>();
        let mut bulbs = world.query::<(&TrafficLightBulb, &Transform)>();
        let mut count = 0;
        for (head, transform, children) in query.iter(world) {
            let approach = network.sites()[head.site]
                .approaches
                .iter()
                .find(|a| {
                    a.head
                        .distance(Vec2::new(transform.translation.x, transform.translation.z))
                        < 1e-4
                })
                .expect("燈頭在某一個方向算好的位置上");
            assert_eq!(approach.group, head.group);
            // 燈泡在燈箱朝來車的那一面：從燈桿往燈泡的方向和行車方向相反
            let toward_cars = -approach.heading.outward();
            for child in children.iter() {
                if let Ok((_, bulb)) = bulbs.get(world, child) {
                    let offset = transform.rotation * bulb.translation;
                    let flat = Vec2::new(offset.x, offset.z).normalize();
                    assert!(flat.dot(toward_cars) > 0.999, "{approach:?}");
                }
            }
            count += 1;
        }
        assert_eq!(count, 39);
    }
}
