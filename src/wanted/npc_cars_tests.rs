//! 遊戲生成的步警、路障，NPC 車都看得到（警車在 `police_vehicle/spawn.rs` 的測試）

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy_rapier3d::prelude::Velocity;

use super::systems::{setup_police_visuals, spawn_police_officer};
use super::*;
use crate::core::GameState;
use crate::player::Player;
use crate::vehicle::seen_by_npc_cars;

fn app(stars: u8) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .insert_resource(WantedLevel { stars, ..default() })
        .insert_resource(GameState {
            player_in_vehicle: true,
            current_vehicle: None,
        })
        .add_systems(Startup, (setup_police_visuals, setup_roadblock_visuals));
    app.update();
    app
}

/// 有 T 的實體
fn all<T: Component>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<T>>()
        .iter(world)
        .collect()
}

#[test]
fn npc_cars_see_police_officers_on_foot() {
    let mut app = app(2);
    app.world_mut()
        .run_system_once(|mut commands: Commands, visuals: Res<PoliceVisuals>| {
            spawn_police_officer(&mut commands, Vec3::ZERO, &visuals, 2);
        })
        .unwrap();
    let officers = all::<PoliceOfficer>(&mut app);
    assert_eq!(officers.len(), 1);
    assert!(seen_by_npc_cars(app.world_mut()).contains(&officers[0]));
}

#[test]
fn npc_cars_see_roadblocks_and_the_officers_manning_them() {
    let mut app = app(3);
    // 玩家開車往北，速度夠快才會有路障
    app.world_mut().spawn((
        Player::default(),
        Transform::default(),
        Velocity::linear(Vec3::NEG_Z * 10.0),
    ));
    app.insert_resource(RoadblockConfig {
        last_spawn_time: f32::NEG_INFINITY,
        ..default()
    });
    app.world_mut()
        .run_system_once(spawn_roadblock_system)
        .unwrap();
    let barriers = all::<RoadblockBarrier>(&mut app);
    let officers = all::<PoliceOfficer>(&mut app);
    assert_eq!(barriers.len(), 2);
    assert!(officers.len() >= 2, "{} 個警察", officers.len());
    let seen = seen_by_npc_cars(app.world_mut());
    for entity in barriers.iter().chain(&officers) {
        assert!(seen.contains(entity), "{entity:?}");
    }
}
