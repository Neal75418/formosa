//! 新西門町的規則檢查（騎樓）：地磚從立面線鋪到一樓的牆、和人行道同一個材質與高度、不壓別的東西；
//! 一般建築一樓的實心範圍。範圍都從蓋出來的實體讀，不呼叫算騎樓的函式（不然是自己驗自己）

use bevy::camera::primitives::MeshAabb;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy_rapier3d::prelude::{Collider, ColliderView};

use super::map_rules::{built_world, layout_of, xz};
use crate::world::{
    face_center, rects_overlap, segment_rect, ArcadeFloor, Building, PlacedBuilding, RoadKind,
    Side, SurfaceKind, FLOOR_HEIGHT, ROAD_Y, SIDEWALK_LIFT,
};

/// 騎樓的深度、柱子的邊長：設計定的數字，這裡另外寫一份
const DEPTH: f32 = 3.5;
const COLUMN: f32 = 0.5;

/// 蓋出來的騎樓地磚：(範圍, 高度, 材質, 實體)
fn arcade_floors(app: &mut App) -> Vec<(Rect, f32, Handle<StandardMaterial>, Entity)> {
    let world = app.world_mut();
    let floors: Vec<(
        Handle<Mesh>,
        GlobalTransform,
        Handle<StandardMaterial>,
        Entity,
    )> = world
        .query_filtered::<(
            &Mesh3d,
            &GlobalTransform,
            &MeshMaterial3d<StandardMaterial>,
            Entity,
        ), With<ArcadeFloor>>()
        .iter(world)
        .map(|(mesh, global, material, entity)| {
            (mesh.0.clone(), *global, material.0.clone(), entity)
        })
        .collect();
    let meshes = world.resource::<Assets<Mesh>>();
    floors
        .into_iter()
        .map(|(mesh, global, material, entity)| {
            let aabb = meshes
                .get(&mesh)
                .and_then(MeshAabb::compute_aabb)
                .expect("地磚有頂點");
            let at = global.translation();
            let rect = Rect::new(
                at.x + aabb.min().x,
                at.z + aabb.min().z,
                at.x + aabb.max().x,
                at.z + aabb.max().z,
            );
            (rect, at.y, material, entity)
        })
        .collect()
}

/// 蓋出來的騎樓地磚範圍
pub(super) fn arcade_floor_rects(app: &mut App) -> Vec<Rect> {
    arcade_floors(app).into_iter().map(|f| f.0).collect()
}

/// 一般建築一樓的實心範圍：沒有騎樓的是整塊碰撞體的外框；有騎樓的是組合碰撞體裡底在地面、
/// 不是柱子（比柱子大）的那一塊
pub(super) fn street_ground_floors(app: &mut App) -> Vec<Rect> {
    let world = app.world_mut();
    world
        .query::<(&Building, &GlobalTransform, &Collider)>()
        .iter(world)
        .filter(|(building, ..)| building.name.is_empty())
        .map(|(_, global, collider)| {
            let at = global.translation();
            let Some(compound) = collider.as_compound() else {
                let half = collider
                    .as_cuboid()
                    .expect("沒有騎樓的是一塊方塊")
                    .half_extents();
                return Rect::from_center_half_size(xz(at), Vec2::new(half.x, half.z));
            };
            let ground: Vec<Rect> = compound
                .shapes()
                .filter_map(|(offset, _, shape)| {
                    let ColliderView::Cuboid(cuboid) = shape else {
                        return None;
                    };
                    let half = cuboid.half_extents();
                    let centre = at + offset;
                    let on_ground = (centre.y - half.y).abs() < 1e-3;
                    let column = half.x * 2.0 <= COLUMN + 1e-3 && half.z * 2.0 <= COLUMN + 1e-3;
                    (on_ground && !column)
                        .then(|| Rect::from_center_half_size(xz(centre), Vec2::new(half.x, half.z)))
                })
                .collect();
            assert_eq!(ground.len(), 1, "一樓只有一塊：{ground:?}");
            ground[0]
        })
        .collect()
}

/// rect 沿著 side 那一面方向的範圍（正面朝南北時是 X、朝東西時是 Z）
fn along(rect: Rect, side: Side) -> (f32, f32) {
    match side {
        Side::North | Side::South => (rect.min.x, rect.max.x),
        Side::West | Side::East => (rect.min.y, rect.max.y),
    }
}

/// rect 在 side 那一面的座標（朝北是 min z、朝東是 max x……）
fn edge(rect: Rect, side: Side) -> f32 {
    let centre = face_center(rect, side);
    match side {
        Side::North | Side::South => centre.y,
        Side::West | Side::East => centre.x,
    }
}

#[test]
fn every_arcade_is_paved_from_the_facade_line_to_the_ground_floor_wall() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let floors = arcade_floor_rects(&mut app);
    let carriageways: Vec<Rect> = layout
        .segments
        .iter()
        .filter(|seg| seg.kind == RoadKind::Asphalt)
        .map(segment_rect)
        .collect();
    // 該有騎樓的：正面中點 2 m 內有車行道路段、樓高至少兩層
    let should_have = |building: &&PlacedBuilding| {
        let centre = face_center(building.rect(), building.facing);
        building.size.y >= 2.0 * FLOOR_HEIGHT - 1e-3
            && carriageways
                .iter()
                .any(|road| centre.distance(centre.clamp(road.min, road.max)) <= 2.0)
    };
    let mut checked = 0;
    let mut set_back = 0;
    for building in layout.street_buildings.iter().filter(should_have) {
        let rect = building.rect();
        let side = building.facing;
        let out = side.outward();
        // 這棟的地磚：蓋住正面往內 1 m 的那一點
        let inside = face_center(rect, side) - out;
        let tile = floors
            .iter()
            .find(|f| f.contains(inside))
            .unwrap_or_else(|| panic!("{} 的騎樓沒鋪地磚", building.name));
        // 裡面那一邊是一樓的牆：正面往內 3.5 m
        let wall = edge(rect, side) - (out.x + out.y) * DEPTH;
        assert!(
            (edge(*tile, side.opposite()) - wall).abs() < 1e-3,
            "{}：地磚裡緣 {}，一樓的牆在 {wall}",
            building.name,
            edge(*tile, side.opposite())
        );
        // 外面那一邊在立面線上：往外 1 cm 就是車行道
        let outer = face_center(*tile, side);
        assert!(
            carriageways
                .iter()
                .any(|road| road.contains(outer + out * 0.01)),
            "{}：地磚外緣 {outer} 外面不是車行道",
            building.name
        );
        assert!(
            !carriageways
                .iter()
                .any(|road| road.contains(outer - out * 0.01)),
            "{}：地磚外緣 {outer} 伸進了車行道",
            building.name
        );
        // 整個面寬
        let (a, b) = (along(*tile, side), along(rect, side));
        assert!(
            (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3,
            "{}：地磚沿正面 {a:?}，建築 {b:?}",
            building.name
        );
        checked += 1;
        set_back += usize::from((edge(*tile, side) - edge(rect, side)).abs() > 1e-3);
    }
    assert_eq!(floors.len(), checked, "地磚一棟一塊");
    assert!(checked > 250, "只有 {checked} 條騎樓");
    // 正面退在立面線後面的錨點，地磚也鋪到立面線
    assert!(set_back > 10, "只有 {set_back} 條地磚比騎樓深");
}

#[test]
fn arcade_floors_look_like_the_sidewalk_beside_them() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let floors = arcade_floors(&mut app);
    assert!(floors.len() > 250, "只有 {} 塊地磚", floors.len());
    // 人行道：照拼路面的結果、在人行道那塊位置上蓋出來的地面
    let sidewalk_centres: Vec<Vec2> = layout
        .road_surfaces()
        .iter()
        .filter(|s| s.kind == SurfaceKind::Sidewalk)
        .map(|s| s.rect.center())
        .collect();
    let world = app.world_mut();
    let sidewalk: Vec<Handle<StandardMaterial>> = world
        .query_filtered::<(&GlobalTransform, &MeshMaterial3d<StandardMaterial>), Without<ArcadeFloor>>()
        .iter(world)
        .filter(|(global, _)| {
            let at = global.translation();
            (at.y - (ROAD_Y + SIDEWALK_LIFT)).abs() < 1e-5
                && sidewalk_centres.iter().any(|c| c.distance(xz(at)) < 1e-3)
        })
        .map(|(_, material)| material.0.clone())
        .collect();
    assert!(sidewalk.len() > 50);
    let meshes = world.resource::<Assets<Mesh>>();
    for (rect, height, material, entity) in &floors {
        assert!(
            (height - (ROAD_Y + SIDEWALK_LIFT)).abs() < 1e-5,
            "{rect:?} 高 {height}"
        );
        assert!(
            sidewalk.contains(material),
            "{rect:?} 的材質不是人行道那一個"
        );
        // 貼圖照世界座標：每 2 m 一張，和人行道接起來
        let tile = 2.0;
        let mesh = meshes
            .get(&world.get::<Mesh3d>(*entity).unwrap().0)
            .unwrap();
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("沒有頂點");
        };
        let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("沒有 UV");
        };
        let at = world.get::<GlobalTransform>(*entity).unwrap().translation();
        for (p, uv) in positions.iter().zip(uvs) {
            let want = (xz(at) + Vec2::new(p[0], p[2])) / tile;
            assert!(
                Vec2::from(*uv).distance(want) < 1e-4,
                "{rect:?}：UV {uv:?}，應是 {want:?}"
            );
        }
    }
}

#[test]
fn arcade_floors_do_not_cover_other_buildings_plazas_or_roads() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let floors = arcade_floor_rects(&mut app);
    assert!(floors.len() > 250, "只有 {} 塊地磚", floors.len());
    for floor in &floors {
        for seg in &layout.segments {
            assert!(
                !rects_overlap(*floor, segment_rect(seg)),
                "{floor:?} 壓到 {}",
                seg.street
            );
        }
        for plaza in &layout.plazas {
            assert!(
                !rects_overlap(*floor, plaza.rect),
                "{floor:?} 壓到廣場 {}",
                plaza.owner
            );
        }
        // 只碰得到自己那一棟（蓋住自己的騎樓），不碰別棟
        let under: Vec<&str> = layout
            .solid_buildings()
            .filter(|b| rects_overlap(*floor, b.rect()))
            .map(|b| b.name.as_str())
            .collect();
        assert_eq!(under.len(), 1, "{floor:?} 壓到 {under:?}");
    }
}
