//! 一般建築蓋成什麼形狀：沒有騎樓的是一塊方塊；有騎樓的是上半部、一樓扣掉騎樓、柱子三種方塊，
//! mesh 合成一個、碰撞體組合成一個（還是一棟一個實體）

use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::facade::{apply_facade_uvs_from, apply_solid_wall_uvs};
use crate::world::{PlacedBuilding, ARCADE_HEIGHT};

/// 建築的一塊方塊：中心與大小相對建築中心，軸向是世界的 X、Z
struct Part {
    centre: Vec3,
    size: Vec3,
    /// 柱子：取純牆色，不貼窗戶
    column: bool,
}

/// 建築拆成的方塊
fn parts(building: &PlacedBuilding) -> Vec<Part> {
    let size = building.size;
    let Some(arcade) = building.arcade() else {
        return vec![Part {
            centre: Vec3::ZERO,
            size,
            column: false,
        }];
    };
    let origin = Vec2::new(building.pos.x, building.pos.z);
    // 一樓的方塊：底在建築的地面、高一層
    let ground_floor = |rect: Rect, column: bool| {
        let centre = rect.center() - origin;
        Part {
            centre: Vec3::new(centre.x, (ARCADE_HEIGHT - size.y) / 2.0, centre.y),
            size: Vec3::new(rect.width(), ARCADE_HEIGHT, rect.height()),
            column,
        }
    };
    // 上半部：整個範圍，從騎樓頂到屋頂
    let mut parts = vec![
        Part {
            centre: Vec3::new(0.0, ARCADE_HEIGHT / 2.0, 0.0),
            size: Vec3::new(size.x, size.y - ARCADE_HEIGHT, size.z),
            column: false,
        },
        ground_floor(arcade.ground_floor, false),
    ];
    parts.extend(arcade.columns.iter().map(|c| ground_floor(*c, true)));
    parts
}

/// 建築的 mesh（相對建築中心）：每一塊方塊各自算外牆 UV，縱向都從建築的地面起算；柱子取純牆色
pub(super) fn street_building_mesh(building: &PlacedBuilding) -> Mesh {
    let ground = -building.size.y / 2.0;
    let mut merged: Option<Mesh> = None;
    for part in parts(building) {
        let mut mesh = Mesh::from(Cuboid::from_size(part.size)).translated_by(part.centre);
        if part.column {
            apply_solid_wall_uvs(&mut mesh);
        } else {
            apply_facade_uvs_from(&mut mesh, ground);
        }
        match merged.as_mut() {
            None => merged = Some(mesh),
            // SAFETY: 每一塊都是 Cuboid 產生、各自補了 UV，頂點屬性一樣，合併不會失敗
            Some(all) => all.merge(&mesh).expect("方塊的頂點屬性都一樣"),
        }
    }
    // SAFETY: parts 至少回傳一塊（沒有騎樓時就是整棟那一塊）
    merged.expect("至少有一塊")
}

/// 建築的碰撞體：沒有騎樓的是一塊方塊，有騎樓的是同樣那幾塊方塊組合起來
pub(super) fn street_building_collider(building: &PlacedBuilding) -> Collider {
    let cuboid = |size: Vec3| Collider::cuboid(size.x / 2.0, size.y / 2.0, size.z / 2.0);
    let parts = parts(building);
    if let [only] = parts.as_slice() {
        return cuboid(only.size);
    }
    Collider::compound(
        parts
            .iter()
            .map(|part| (part.centre, Quat::IDENTITY, cuboid(part.size)))
            .collect(),
    )
}
