//! 建築系統
//!
//! 處理各種建築類型的生成邏輯

mod arcade;
#[cfg(test)]
mod arcade_tests;
mod commercial;
mod entertainment;
mod facade;
#[cfg(test)]
mod facing_tests;
mod generic;
mod services;
mod street;

pub use commercial::*;
pub use entertainment::*;
pub use facade::*;
pub use generic::*;
pub use services::*;
pub use street::*;

use crate::world::{Building, BuildingType, PlacedBuilding};
use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

/// 建築風格枚舉
#[derive(Clone, Copy)]
pub enum BuildingStyle {
    Wannien,
    Donki,
    Eslite,
    ModernGrid,
    Cinema,
    Hotel,
    GameCenter,
    TattooShop,
    FastFood,
    ConvenienceStore,
    StreetWear,
    ClawMachine,
    Daiso,
    ParkingGarage,
    Generic,
}

/// 建築基礎參數 (消除重複程式碼用)
pub struct BuildingParams<'a> {
    /// 中心與朝向：本地 +Z 是正面，w 沿本地 X、d 沿本地 Z
    pub at: Transform,
    pub w: f32,
    pub h: f32,
    pub d: f32,
    pub name: &'a str,
}

/// 建築材質設定
pub struct BuildingMaterialConfig {
    pub base_color: Color,
    pub perceptual_roughness: f32,
    pub metallic: f32,
}

impl Default for BuildingMaterialConfig {
    fn default() -> Self {
        Self {
            base_color: Color::srgb(0.5, 0.5, 0.5),
            perceptual_roughness: 0.8,
            metallic: 0.0,
        }
    }
}

/// 建築類型派發（根據名稱關鍵字匹配）
pub fn match_building_type(name: &str) -> BuildingStyle {
    // 定義匹配規則：(關鍵字列表, 建築風格)
    const PATTERNS: &[(&[&str], BuildingStyle)] = &[
        (&["萬年", "Wannien"], BuildingStyle::Wannien),
        (&["Donki", "唐吉"], BuildingStyle::Donki),
        (&["誠品", "成品", "Eslite"], BuildingStyle::Eslite),
        (&["H&M", "UNIQLO"], BuildingStyle::ModernGrid),
        (&["Cinema", "影城"], BuildingStyle::Cinema),
        (&["Hotel", "Just Sleep"], BuildingStyle::Hotel),
        (&["湯姆熊", "遊戲", "彈珠台"], BuildingStyle::GameCenter),
        (&["刺青", "TATTOO"], BuildingStyle::TattooShop),
        (&["麥當勞", "摩斯", "肯德基"], BuildingStyle::FastFood),
        (
            &["全家", "7-ELEVEN", "50嵐"],
            BuildingStyle::ConvenienceStore,
        ),
        (&["潮牌", "古著", "球鞋"], BuildingStyle::StreetWear),
        (&["夾娃娃"], BuildingStyle::ClawMachine),
        (&["大創"], BuildingStyle::Daiso),
        (&["停車場"], BuildingStyle::ParkingGarage),
    ];

    for (keywords, style) in PATTERNS {
        if keywords.iter().any(|kw| name.contains(kw)) {
            return *style;
        }
    }
    BuildingStyle::Generic
}

/// 生成建築基礎結構（消除重複程式碼）
/// 返回 `EntityCommands` 以供後續添加子實體
pub fn spawn_building_base<'a>(
    cmd: &'a mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    params: &BuildingParams,
    config: BuildingMaterialConfig,
) -> EntityCommands<'a> {
    cmd.spawn((
        Mesh3d(meshes.add(Cuboid::new(params.w, params.h, params.d))),
        MeshMaterial3d(mats.add(StandardMaterial {
            base_color: config.base_color,
            perceptual_roughness: config.perceptual_roughness,
            metallic: config.metallic,
            ..default()
        })),
        params.at,
        GlobalTransform::default(),
        Visibility::default(),
        InheritedVisibility::default(),
        ViewVisibility::default(),
        Collider::cuboid(params.w / 2.0, params.h / 2.0, params.d / 2.0),
        Building {
            name: params.name.to_string(),
            building_type: BuildingType::Shop,
        },
        FacadeShell,
    ))
}

/// 通用建築生成函數：根據名稱派發到專屬邏輯
pub fn spawn_rich_building(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    building: &PlacedBuilding,
) {
    // 舊造型的門面都畫在本地 +Z：整棟轉向正面，面寬、進深照正面量，碰撞體外框還是地圖資料的外框
    let at = building.front_transform();
    let Vec3 {
        x: width,
        y: height,
        z: depth,
    } = building.front_size();
    let name = building.name.as_str();
    match match_building_type(name) {
        BuildingStyle::Wannien => {
            spawn_wannien(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::Donki => {
            spawn_donki(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::Eslite => {
            spawn_eslite(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::ModernGrid => {
            spawn_modern_grid(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::Cinema => {
            spawn_cinema(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::Hotel => {
            spawn_hotel(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::GameCenter => {
            spawn_game_center(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::TattooShop => {
            spawn_tattoo_shop(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::FastFood => {
            spawn_fast_food(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::ConvenienceStore => {
            spawn_convenience_store(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::StreetWear => {
            spawn_streetwear_shop(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::ClawMachine => {
            spawn_claw_machine(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::Daiso => {
            spawn_daiso(commands, meshes, materials, at, width, height, depth, name);
        }
        BuildingStyle::ParkingGarage => {
            crate::world::spawn_parking_garage(
                commands, meshes, materials, at, width, height, depth, name,
            );
        }
        BuildingStyle::Generic => {
            spawn_generic_building(commands, meshes, materials, at, width, height, depth, name);
        }
    }
}

/// 地標正面整面都有牆的高度（離地）：掛在正面的東西（霓虹招牌）不能超過它，不然會懸在半空
pub fn full_front_wall_height(building: &PlacedBuilding) -> f32 {
    match match_building_type(&building.name) {
        BuildingStyle::Generic => generic_full_front_height(&building.name, building.size.y),
        _ => building.size.y,
    }
}

/// 碰撞體在世界裡的外框：(最小角, 最大角)；看旋轉，不分形狀（組合碰撞體是每一塊合起來的外框）
#[cfg(test)]
pub(crate) fn collider_bounds(collider: &Collider, at: &GlobalTransform) -> (Vec3, Vec3) {
    use bevy_rapier3d::rapier::math::Isometry;
    let (_, rotation, translation) = at.to_scale_rotation_translation();
    let aabb = collider
        .raw
        .compute_aabb(&Isometry::from_parts(translation.into(), rotation.into()));
    (
        Vec3::new(aabb.mins.x, aabb.mins.y, aabb.mins.z),
        Vec3::new(aabb.maxs.x, aabb.maxs.y, aabb.maxs.z),
    )
}

/// 碰撞體在世界裡的外框（x 是世界 X、y 是世界 Z）：看旋轉，不分形狀
#[cfg(test)]
pub(crate) fn collider_footprint(collider: &Collider, at: &GlobalTransform) -> Rect {
    let (min, max) = collider_bounds(collider, at);
    Rect::new(min.x, min.z, max.x, max.z)
}
