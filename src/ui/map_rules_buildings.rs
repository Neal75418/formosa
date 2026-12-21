//! 新西門町的規則檢查（建築與招牌）：每棟建築都蓋出來、朝向與外框照地圖資料、不重疊不壓路，
//! 頂樓加蓋的比例，霓虹招牌貼著牆。共用的啟動流程與工具在 `map_rules`

use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::map_rules::{building_rects, built_world, layout_of, signed_distance, xz};
use crate::world::{collider_bounds, collider_footprint, rects_overlap, segment_rect, Building};

#[test]
fn every_landmark_in_the_data_is_built() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let built = building_rects(&mut app);
    for landmark in &layout.buildings {
        assert!(
            built.iter().any(|(name, _)| *name == landmark.name),
            "{} 沒蓋出來",
            landmark.name
        );
    }
}

#[test]
fn every_landmark_faces_its_front_and_fills_its_rect() {
    // 舊造型的門面在本地 +Z：本體要轉向地圖資料的正面，碰撞體外框還是地圖資料的外框
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    let roots: Vec<(String, GlobalTransform, Collider)> = world
        .query::<(&Building, &GlobalTransform, &Collider)>()
        .iter(world)
        .map(|(building, global, collider)| (building.name.clone(), *global, collider.clone()))
        .collect();
    let mut turned = 0;
    for landmark in &layout.buildings {
        let (_, global, collider) = roots
            .iter()
            .find(|(name, ..)| *name == landmark.name)
            .unwrap_or_else(|| panic!("{} 沒蓋出來", landmark.name));
        let want = Quat::from_rotation_y(landmark.facing.yaw());
        assert!(
            global.rotation().angle_between(want) < 1e-3,
            "{} 正面朝 {:?}，本體的旋轉是 {:?}",
            landmark.name,
            landmark.facing,
            global.rotation()
        );
        let got = collider_footprint(collider, global);
        let rect = landmark.rect();
        assert!(
            got.min.distance(rect.min) < 1e-3 && got.max.distance(rect.max) < 1e-3,
            "{}：碰撞體外框 {got:?}，地圖資料 {rect:?}",
            landmark.name
        );
        if landmark.facing != crate::world::Side::South {
            turned += 1;
        }
    }
    assert!(
        turned >= 3,
        "只有 {turned} 棟地標不是朝南，這條檢查沒驗到轉向"
    );
}

#[test]
fn every_street_building_in_the_data_is_built() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    // 一般建築不掛名字；每一棟碰撞體在世界裡的外框要和地圖資料一樣（有騎樓的是組合碰撞體，外框仍是整個範圍）
    let built: Vec<(Vec3, Vec3)> = world
        .query::<(&Building, &GlobalTransform, &Collider)>()
        .iter(world)
        .filter(|(building, ..)| building.name.is_empty())
        .map(|(_, transform, collider)| {
            let (min, max) = collider_bounds(collider, transform);
            ((min + max) / 2.0, max - min)
        })
        .collect();
    assert_eq!(built.len(), layout.street_buildings.len());
    assert!(built.len() > 300, "只有 {} 棟", built.len());
    for building in &layout.street_buildings {
        assert!(
            built
                .iter()
                .any(|(pos, size)| pos.distance(building.pos) < 1e-3
                    && size.distance(building.size) < 1e-3),
            "{} 沒有蓋出來",
            building.name
        );
    }
}

#[test]
fn about_three_in_ten_low_street_buildings_have_a_rooftop_shed_facing_every_way() {
    use crate::world::{rooftop_shed, RooftopShed, Side};
    let mut app = built_world();
    let layout = layout_of(&app);
    let low: Vec<_> = layout
        .street_buildings
        .iter()
        .filter(|b| (b.size.y / 3.5).round() <= 5.0)
        .collect();
    let with_shed: Vec<_> = low.iter().filter(|b| rooftop_shed(b).is_some()).collect();
    let world = app.world_mut();
    let built = world
        .query_filtered::<(), With<RooftopShed>>()
        .iter(world)
        .count();
    assert_eq!(built, with_shed.len(), "每個要加蓋的都蓋了");
    let share = with_shed.len() as f32 / low.len() as f32;
    assert!(
        (0.2..=0.4).contains(&share),
        "5 層以下 {} 棟，{} 棟加蓋",
        low.len(),
        with_shed.len()
    );
    for facing in Side::ALL {
        assert!(
            with_shed.iter().any(|b| b.facing == facing),
            "沒有朝 {facing:?} 的加蓋，四個方向沒驗到"
        );
    }
}

#[test]
fn buildings_do_not_overlap_each_other() {
    let mut app = built_world();
    let built = building_rects(&mut app);
    assert!(built.len() >= 2);
    for (i, (a, rect_a)) in built.iter().enumerate() {
        for (b, rect_b) in &built[i + 1..] {
            assert!(!rects_overlap(*rect_a, *rect_b), "{a} 和 {b} 重疊");
        }
    }
}

#[test]
fn buildings_stay_off_the_roads_and_inside_the_bounds() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let area = layout.pedestrian_area();
    for (name, rect) in building_rects(&mut app) {
        for seg in &layout.segments {
            assert!(
                !rects_overlap(rect, segment_rect(seg)),
                "{name} 壓到 {}",
                seg.street
            );
        }
        assert!(
            area.contains(rect.min) && area.contains(rect.max),
            "{name} 超出邊界"
        );
    }
}

#[test]
fn neon_signs_hang_on_a_wall() {
    // 招牌中心要在某棟建築的牆外 0.5 m 以內：不懸空、也不埋在牆裡
    let mut app = built_world();
    let buildings = building_rects(&mut app);
    let world = app.world_mut();
    let signs: Vec<(String, Vec2)> = world
        .query::<(&Name, &GlobalTransform)>()
        .iter(world)
        .filter(|(name, _)| name.as_str().starts_with("NeonSign_"))
        .map(|(name, global)| (name.as_str().to_string(), xz(global.translation())))
        .collect();
    assert_eq!(signs.len(), 5);
    for (name, pos) in signs {
        let gap = buildings
            .iter()
            .map(|(_, rect)| signed_distance(*rect, pos))
            .fold(f32::INFINITY, f32::min);
        assert!(gap > 0.0 && gap <= 0.5, "{name} 離最近的牆 {gap} m");
    }
}

#[test]
fn neon_sign_lights_are_outside_the_wall() {
    // 招牌貼著牆掛：它的光源要在牆外（街上那一側），不能落在建築裡
    let mut app = built_world();
    let buildings = building_rects(&mut app);
    let world = app.world_mut();
    let signs: Vec<Entity> = world
        .query::<(Entity, &Name)>()
        .iter(world)
        .filter(|(_, name)| name.as_str().starts_with("NeonSign_"))
        .map(|(entity, _)| entity)
        .collect();
    let lights: Vec<Vec3> = world
        .query_filtered::<(&GlobalTransform, &ChildOf), With<PointLight>>()
        .iter(world)
        .filter(|(_, parent)| signs.contains(&parent.parent()))
        .map(|(global, _)| global.translation())
        .collect();
    assert_eq!(lights.len(), signs.len());
    for pos in lights {
        let gap = buildings
            .iter()
            .map(|(_, rect)| signed_distance(*rect, xz(pos)))
            .fold(f32::INFINITY, f32::min);
        assert!(gap > 0.5, "招牌的燈 {pos} 離牆 {gap} m");
    }
}

/// mesh 在世界裡的外框（看旋轉）：本地外框的八個角換到世界座標
fn world_box(aabb: bevy::camera::primitives::Aabb, global: &GlobalTransform) -> (Vec3, Vec3) {
    let (center, half) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
    let mut min = Vec3::INFINITY;
    let mut max = Vec3::NEG_INFINITY;
    for corner in 0..8u8 {
        let sign = Vec3::new(
            if corner & 1 == 0 { -1.0 } else { 1.0 },
            if corner & 2 == 0 { -1.0 } else { 1.0 },
            if corner & 4 == 0 { -1.0 } else { 1.0 },
        );
        let point = global.transform_point(center + half * sign);
        min = min.min(point);
        max = max.max(point);
    }
    (min, max)
}

#[test]
fn neon_signs_have_part_of_a_building_right_behind_them() {
    // 碰撞體外框是整棟的範圍，但通用造型的雙塔、階梯，上半部比外框窄：
    // 招牌中心背後 0.5 m 那一點要落在建築本體或它子實體的 mesh 外框（AABB）裡，不能懸在半空。
    // 只看中心那一點；外框比實體寬（圓柱外框的角落是空的），那一點落在空角裡也會過
    use bevy::camera::primitives::MeshAabb;
    let mut app = built_world();
    let world = app.world_mut();
    let roots: Vec<Entity> = world
        .query_filtered::<Entity, With<Building>>()
        .iter(world)
        .collect();
    let parts: Vec<(GlobalTransform, Handle<Mesh>)> = world
        .query::<(Entity, &GlobalTransform, &Mesh3d, Option<&ChildOf>)>()
        .iter(world)
        .filter(|(entity, _, _, parent)| {
            roots.contains(entity) || parent.is_some_and(|p| roots.contains(&p.parent()))
        })
        .map(|(_, global, mesh, _)| (*global, mesh.0.clone()))
        .collect();
    let meshes = world.resource::<Assets<Mesh>>();
    let boxes: Vec<(Vec3, Vec3)> = parts
        .iter()
        .map(|(global, mesh)| {
            let aabb = meshes.get(mesh).and_then(MeshAabb::compute_aabb).unwrap();
            world_box(aabb, global)
        })
        .collect();
    let signs: Vec<(String, GlobalTransform, Collider)> = world
        .query::<(&Name, &GlobalTransform, &Collider)>()
        .iter(world)
        .filter(|(name, ..)| name.as_str().starts_with("NeonSign_"))
        .map(|(name, global, collider)| (name.as_str().to_string(), *global, collider.clone()))
        .collect();
    assert_eq!(signs.len(), 5);
    for (name, global, collider) in signs {
        let half = collider.as_cuboid().expect("招牌是方塊").half_extents();
        let outward = global.rotation() * Vec3::Z;
        let behind = global.translation() - outward * (half.z + 0.5);
        assert!(
            boxes
                .iter()
                .any(|(min, max)| behind.cmpge(*min).all() && behind.cmple(*max).all()),
            "{name}：背後 0.5 m 的 {behind} 沒有建築"
        );
    }
}
