//! 街道家具、斑馬線、特殊元素

use bevy::prelude::*;

use crate::world::characters::spawn_cover_points;
use crate::world::constants::{ROAD_MARKING_Y_OFFSET, ROAD_Y};
use crate::world::roads::spawn_zebra_crossing;
use crate::world::street_furniture::{
    spawn_graffiti_wall, spawn_lamppost, spawn_movie_billboard, spawn_trash_can,
    spawn_vending_machine,
};
use crate::world::WorldMaterials;
use crate::world::{
    billboard_placements, graffiti_wall_position, lamppost_points, trash_can_points,
    vending_machine_points, zebra_crossing_placements, CurbPoint, MapLayout,
};

/// 路燈、自動販賣機、垃圾桶生成：位置沿著路網推算
pub(super) fn setup_street_furniture(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    layout: &MapLayout,
) {
    let ground = |point: &CurbPoint| Vec3::new(point.pos.x, 0.0, point.pos.y);

    let lampposts = lamppost_points(layout);
    for point in &lampposts {
        spawn_lamppost(commands, meshes, materials, ground(point));
    }
    info!("💡 已生成 {} 盞路燈", lampposts.len());

    let vending_machines = vending_machine_points(layout);
    for (i, point) in vending_machines.iter().enumerate() {
        // 正面（本地 +Z）朝路中間；三種機型輪流
        let yaw = point.yaw();
        #[allow(clippy::cast_possible_truncation)]
        let variant = (i % 3) as u8;
        spawn_vending_machine(commands, meshes, materials, ground(point), yaw, variant);
    }
    info!("🥤 已生成 {} 台自動販賣機", vending_machines.len());

    let trash_cans = trash_can_points(layout);
    for point in &trash_cans {
        spawn_trash_can(commands, meshes, materials, ground(point));
    }
    info!("🗑️ 已生成 {} 個垃圾桶", trash_cans.len());
}

/// 斑馬線生成：每個號誌路口，有路的那幾邊各一條
pub(super) fn setup_zebra_crossings(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    world_mats: &WorldMaterials,
    layout: &MapLayout,
) {
    let zebra_mat = world_mats.zebra_white.clone();
    let crossings = zebra_crossing_placements(layout, ROAD_Y + ROAD_MARKING_Y_OFFSET);
    for (center, length, is_east_west) in &crossings {
        spawn_zebra_crossing(
            commands,
            meshes,
            &zebra_mat,
            *center,
            *length,
            *is_east_west,
        );
    }
    info!(
        "🦓 已生成 {} 條斑馬線於 {} 個交叉口",
        crossings.len(),
        layout.signals.len()
    );
}

/// 電影看板、塗鴉牆、掩體點生成
pub(super) fn setup_special_elements(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    layout: &MapLayout,
) {
    // 電影看板：動作片、科幻片、喜劇片
    let billboard_colors = [
        Color::srgb(1.0, 0.3, 0.2),
        Color::srgb(0.2, 0.5, 1.0),
        Color::srgb(1.0, 0.8, 0.2),
    ];
    let billboards = billboard_placements(layout);
    for ((pos, yaw), color) in billboards.iter().zip(billboard_colors) {
        spawn_movie_billboard(commands, meshes, materials, *pos, *yaw, color);
    }
    info!("🎬 已生成 {} 個電影看板", billboards.len());

    spawn_graffiti_wall(commands, meshes, materials, graffiti_wall_position(layout));

    // AI 掩體點
    spawn_cover_points(commands, layout);
}
