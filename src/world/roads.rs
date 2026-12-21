//! 道路系統
//!
//! 照拼路面的結果生成路面（車行道、人行道、路緣石、分隔島、徒步鋪面）、車道標線與斑馬線

use std::collections::HashMap;

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

use super::constants::{LANE_LINE_TOP, MARKING_THICKNESS};
use super::map_data::{Marking, MarkingColor};

/// 標記：騎樓底下的地磚（從立面線鋪到一樓的牆，和人行道同一個材質）
#[derive(Component)]
pub struct ArcadeFloor;

/// XZ 平面上一塊矩形路面的 `Mesh`：以矩形中心為原點（`Transform` 放在矩形中心），
/// UV 照世界座標（每 `tile_size` 公尺鋪一張貼圖）。路面切成很多塊之後，相鄰兩塊的貼圖才接得起來
pub fn world_tiled_plane(rect: Rect, tile_size: f32) -> Mesh {
    let centre = rect.center();
    let mut mesh = Plane3d::default()
        .mesh()
        .size(rect.width(), rect.height())
        .build();
    let uvs: Vec<[f32; 2]> = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(positions)) => positions
            .iter()
            .map(|p| [(centre.x + p[0]) / tile_size, (centre.y + p[2]) / tile_size])
            .collect(),
        _ => unreachable!("Plane3d 的頂點是 Float32x3"),
    };
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh
}

/// 車道標線的材質：白、黃各一個
pub struct MarkingMaterials {
    pub white: Handle<StandardMaterial>,
    pub yellow: Handle<StandardMaterial>,
}

/// 生成車道標線：薄薄一片，頂面在 `LANE_LINE_TOP`；同尺寸的標線（車道虛線）共用一個 mesh
pub fn spawn_lane_markings(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &MarkingMaterials,
    road_y: f32,
    markings: &[Marking],
) {
    // 以 0.1 mm 為單位的尺寸 → mesh
    let mut shared: HashMap<(i64, i64), Handle<Mesh>> = HashMap::new();
    for m in markings {
        let size = m.rect.size();
        #[allow(clippy::cast_possible_truncation)]
        let key = (
            (f64::from(size.x) * 10_000.0).round() as i64,
            (f64::from(size.y) * 10_000.0).round() as i64,
        );
        let mesh = shared
            .entry(key)
            .or_insert_with(|| meshes.add(Cuboid::new(size.x, MARKING_THICKNESS, size.y)))
            .clone();
        let material = match m.color {
            MarkingColor::White => materials.white.clone(),
            MarkingColor::Yellow => materials.yellow.clone(),
        };
        let centre = m.rect.center();
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_xyz(
                centre.x,
                road_y + LANE_LINE_TOP - MARKING_THICKNESS / 2.0,
                centre.y,
            ),
        ));
    }
}

/// 斑馬線每條條紋的中心與尺寸：條紋沿斑馬線延伸的方向（行人行走方向）排開、橫跨整條路；
/// 每條沿車流方向長 5 m、沿行人行走方向寬 0.5 m
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn zebra_stripes(center: Vec3, length: f32, is_east_west: bool) -> Vec<(Vec3, Vec3)> {
    // 斑馬線規格：寬 5m，白線寬 0.5m，間隔 0.5m
    let stripe_width = 0.5;
    let stripe_gap = 0.5;
    let crossing_width = 5.0; // 行人穿越區域寬度
    let stripe_count = (length / (stripe_width + stripe_gap)) as i32;
    (0..stripe_count)
        .map(|i| {
            // 以中心對稱：第一條和最後一條離中心一樣遠
            let offset = (i as f32 - (stripe_count - 1) as f32 / 2.0) * (stripe_width + stripe_gap);
            let (x, z, sx, sz) = if is_east_west {
                // 沿 X 延伸：條紋沿 X 排開，每條沿 Z 長 5 m
                (center.x + offset, center.z, stripe_width, crossing_width)
            } else {
                // 沿 Z 延伸：條紋沿 Z 排開，每條沿 X 長 5 m
                (center.x, center.z + offset, crossing_width, stripe_width)
            };
            (
                Vec3::new(x, center.y, z),
                Vec3::new(sx, MARKING_THICKNESS, sz),
            )
        })
        .collect()
}

/// 生成斑馬線
pub fn spawn_zebra_crossing(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    material: &Handle<StandardMaterial>,
    center: Vec3,
    length: f32,        // 斑馬線總長度
    is_east_west: bool, // true = 東西向 (X方向), false = 南北向 (Z方向)
) {
    for (pos, size) in zebra_stripes(center, length, is_east_west) {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(pos),
            GlobalTransform::default(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn east_west_crossing_stripes_span_the_road_along_x() {
        // 沿 X 延伸的斑馬線（橫跨南北向的路）：條紋 X 0.5 × Z 5，沿 X 排開、以中心對稱
        let stripes = zebra_stripes(Vec3::new(0.0, 0.06, -10.0), 15.0, true);
        assert_eq!(stripes.len(), 15);
        assert_eq!(
            stripes[0],
            (
                Vec3::new(-7.0, 0.06, -10.0),
                Vec3::new(0.5, MARKING_THICKNESS, 5.0)
            )
        );
        assert_eq!(
            stripes[14],
            (
                Vec3::new(7.0, 0.06, -10.0),
                Vec3::new(0.5, MARKING_THICKNESS, 5.0)
            )
        );
    }

    #[test]
    fn north_south_crossing_stripes_span_the_road_along_z() {
        let stripes = zebra_stripes(Vec3::new(-10.0, 0.06, 50.0), 16.0, false);
        assert_eq!(stripes.len(), 16);
        assert_eq!(
            stripes[0],
            (
                Vec3::new(-10.0, 0.06, 42.5),
                Vec3::new(5.0, MARKING_THICKNESS, 0.5)
            )
        );
        assert_eq!(
            stripes[15],
            (
                Vec3::new(-10.0, 0.06, 57.5),
                Vec3::new(5.0, MARKING_THICKNESS, 0.5)
            )
        );
    }

    #[test]
    fn world_tiled_plane_uvs_follow_world_coordinates() {
        // 矩形 x 2～6、z 10～12（中心 4, 11），每 2 m 一張貼圖：頂點以中心為原點，UV＝世界座標 ÷ 2
        let mesh = world_tiled_plane(Rect::new(2.0, 10.0, 6.0, 12.0), 2.0);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("沒有頂點");
        };
        let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("沒有 UV");
        };
        let mut corners: Vec<(i32, i32)> = Vec::new();
        for (p, uv) in positions.iter().zip(uvs) {
            assert_eq!(p[1], 0.0);
            let world = (4.0 + p[0], 11.0 + p[2]);
            assert_eq!(*uv, [world.0 / 2.0, world.1 / 2.0]);
            #[allow(clippy::cast_possible_truncation)]
            corners.push((world.0.round() as i32, world.1.round() as i32));
        }
        corners.sort_unstable();
        assert_eq!(corners, [(2, 10), (2, 12), (6, 10), (6, 12)]);
    }
}
