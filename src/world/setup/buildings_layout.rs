//! 建築與霓虹燈配置

use bevy::prelude::*;

use crate::world::buildings::{
    full_front_wall_height, spawn_rich_building, spawn_street_buildings, FacadeTextures,
};
use crate::world::{neon_sign_placement, spawn_neon_sign, MapLayout, NeonSign};

/// 建築生成：地圖資料裡的每一棟地標（各有造型），以及錨點與街屋（方塊加外牆貼圖）。
/// 重疊在讀檔、擺放時就處理掉了，這裡不會少蓋
pub(super) fn setup_buildings(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    facade_textures: &FacadeTextures,
    layout: &MapLayout,
) {
    for b in &layout.buildings {
        spawn_rich_building(commands, meshes, materials, b);
    }
    spawn_street_buildings(
        commands,
        meshes,
        materials,
        facade_textures,
        &layout.street_buildings,
    );
    info!(
        "🏢 已新增 {} 棟地標、{} 棟一般建築",
        layout.buildings.len(),
        layout.street_buildings.len()
    );
}

/// 霓虹燈招牌生成：掛在地標正面
pub(super) fn setup_neon_signs(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    layout: &MapLayout,
) {
    // (建築, 招牌的寬高厚, 文字, 燈光)
    let neon_signs: [(&str, Vec3, &str, NeonSign); 5] = [
        (
            "萬年大樓",
            Vec3::new(6.0, 1.5, 0.3),
            "萬年",
            NeonSign::flickering(Color::srgb(1.0, 0.2, 0.1), 10.0),
        ),
        (
            "西門紅樓",
            Vec3::new(4.0, 1.0, 0.3),
            "紅樓",
            NeonSign::steady(Color::srgb(1.0, 0.8, 0.3), 6.0),
        ),
        (
            "成品生活",
            Vec3::new(4.0, 1.0, 0.3),
            "成品",
            NeonSign::steady(Color::srgb(0.2, 0.9, 0.4), 7.0),
        ),
        (
            "獅子林大樓",
            Vec3::new(3.0, 0.8, 0.3),
            "老店",
            NeonSign::broken(Color::srgb(0.8, 0.2, 0.3), 6.0),
        ),
        (
            "in87 影城",
            Vec3::new(5.0, 1.2, 0.3),
            "in87",
            NeonSign::flickering(Color::srgb(1.0, 0.2, 0.2), 9.0),
        ),
    ];

    let count = neon_signs.len();
    for (building, size, text, neon) in neon_signs {
        let building = layout.building(building);
        let (position, yaw) = neon_sign_placement(building, full_front_wall_height(building), size);
        spawn_neon_sign(commands, meshes, materials, position, yaw, size, text, neon);
    }
    info!("✨ 已生成 {} 個霓虹燈招牌", count);
}
