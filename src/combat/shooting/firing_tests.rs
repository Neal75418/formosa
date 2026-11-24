//! 子彈命中的傷害計算

use bevy::ecs::system::RunSystemOnce;

use super::*;
use crate::combat::HeadHitbox;

#[test]
fn a_bullet_in_the_head_deals_the_headshot_damage_and_elsewhere_the_normal_damage() {
    // 基礎傷害 10、衰減到一半：打在頭上 ×2.5，打在身上、或打在沒有頭的東西（玻璃、木板、車）上照原樣
    let mut world = World::new();
    let enemy = world
        .spawn((
            Transform::from_xyz(0.0, 0.8, 0.0),
            HeadHitbox { bottom: 0.47 },
        ))
        .id();
    let glass = world.spawn(Transform::from_xyz(0.0, 0.8, 0.0)).id();
    let hits = world
        .run_system_once(move |heads: HeadTargets| {
            [
                calculate_hit_damage(10.0, 0.5, enemy, Vec3::new(0.0, 1.3, 0.0), &heads),
                calculate_hit_damage(10.0, 0.5, enemy, Vec3::new(0.0, 0.9, 0.0), &heads),
                calculate_hit_damage(10.0, 0.5, glass, Vec3::new(0.0, 1.3, 0.0), &heads),
            ]
        })
        .unwrap();
    assert_eq!(hits, [(12.5, true), (5.0, false), (5.0, false)]);
}
