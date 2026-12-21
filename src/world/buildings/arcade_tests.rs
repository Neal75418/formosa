//! 一般建築的騎樓蓋出來的樣子：組合碰撞體、合成的 mesh 與外牆 UV、共用 mesh 的鍵

use bevy::ecs::system::RunSystemOnce;
use bevy::mesh::VertexAttributeValues;
use bevy_rapier3d::prelude::{Collider, ColliderView};

use super::facade::facade_uv;
use super::*;
use crate::world::{FrontRoad, RoadKind, Side, ARCADE_HEIGHT};

/// 面寬 width、進深 12、高 14（4 層）的一般建築，中心在 (x, 7, 50)，正面朝 facing
fn street_building(
    x: f32,
    facing: Side,
    width: f32,
    front_road: Option<FrontRoad>,
) -> PlacedBuilding {
    let size = match facing {
        Side::North | Side::South => Vec3::new(width, 14.0, 12.0),
        Side::West | Side::East => Vec3::new(12.0, 14.0, width),
    };
    PlacedBuilding {
        name: format!("x{x}"),
        pos: Vec3::new(x, 7.0, 50.0),
        size,
        facing,
        front_road,
    }
}

fn arcaded(x: f32, facing: Side, width: f32) -> PlacedBuilding {
    let road = FrontRoad {
        kind: RoadKind::Asphalt,
        gap: 0.0,
    };
    street_building(x, facing, width, Some(road))
}

fn plain(x: f32, facing: Side, width: f32) -> PlacedBuilding {
    street_building(x, facing, width, None)
}

/// 只掛資產、不開視窗的 App：蓋出 buildings
fn built(buildings: Vec<PlacedBuilding>) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_resource::<FacadeTextures>();
    app.world_mut()
        .run_system_once(
            move |mut commands: Commands,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>,
                  textures: Res<FacadeTextures>| {
                spawn_street_buildings(
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    &textures,
                    &buildings,
                );
            },
        )
        .unwrap();
    app
}

/// 蓋出來的建築：(中心 x, 碰撞體, mesh)
fn spawned(app: &mut App) -> Vec<(f32, Collider, Handle<Mesh>)> {
    let world = app.world_mut();
    let mut all: Vec<(f32, Collider, Handle<Mesh>)> = world
        .query_filtered::<(&Transform, &Collider, &Mesh3d), With<Building>>()
        .iter(world)
        .map(|(t, c, m)| (t.translation.x, c.clone(), m.0.clone()))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all
}

/// 一塊方塊在世界裡的範圍：(最小角, 最大角)
type WorldBox = (Vec3, Vec3);

/// 組合碰撞體的每一塊方塊在世界裡的範圍；每一塊都要是沒轉的方塊
fn collider_boxes(collider: &Collider, at: Vec3) -> Vec<WorldBox> {
    let compound = collider.as_compound().expect("有騎樓的是組合碰撞體");
    compound
        .shapes()
        .map(|(offset, rotation, shape)| {
            assert!(rotation.angle_between(Quat::IDENTITY) < 1e-5, "方塊不轉");
            let ColliderView::Cuboid(cuboid) = shape else {
                panic!("每一塊都是方塊");
            };
            let half = cuboid.half_extents();
            (at + offset - half, at + offset + half)
        })
        .collect()
}

/// xz 是 rect、高度從 bottom 到 top 的方塊
fn world_box(rect: Rect, bottom: f32, top: f32) -> WorldBox {
    (
        Vec3::new(rect.min.x, bottom, rect.min.y),
        Vec3::new(rect.max.x, top, rect.max.y),
    )
}

/// 一樓：從正面往內 3.5 m 起到背面（照設計寫死，不讀 arcade()）
fn behind_the_arcade(rect: Rect, facing: Side) -> Rect {
    const DEPTH: f32 = 3.5;
    let (mut min, mut max) = (rect.min, rect.max);
    match facing {
        Side::North => min.y += DEPTH,
        Side::South => max.y -= DEPTH,
        Side::West => min.x += DEPTH,
        Side::East => max.x -= DEPTH,
    }
    Rect { min, max }
}

fn same_box(a: WorldBox, b: WorldBox) -> bool {
    a.0.distance(b.0) < 1e-4 && a.1.distance(b.1) < 1e-4
}

#[test]
fn an_arcaded_building_is_solid_above_the_arcade_behind_it_and_at_its_columns() {
    for facing in Side::ALL {
        for width in [6.0, 12.0] {
            let building = arcaded(0.0, facing, width);
            let arcade = building.arcade().unwrap();
            let mut app = built(vec![building.clone()]);
            let (_, collider, _) = spawned(&mut app).remove(0);
            let got = collider_boxes(&collider, building.pos);
            // 上半部蓋住整個範圍（含騎樓頂上）、一樓從正面往內 3.5 m 到背面、柱子照 arcade() 一根一塊
            let mut want = vec![
                world_box(building.rect(), ARCADE_HEIGHT, 14.0),
                world_box(
                    behind_the_arcade(building.rect(), facing),
                    0.0,
                    ARCADE_HEIGHT,
                ),
            ];
            want.extend(
                arcade
                    .columns
                    .iter()
                    .map(|c| world_box(*c, 0.0, ARCADE_HEIGHT)),
            );
            assert_eq!(got.len(), want.len(), "{facing:?} 寬 {width}：{got:?}");
            for w in &want {
                assert!(
                    got.iter().any(|g| same_box(*g, *w)),
                    "{facing:?} 寬 {width}：少了 {w:?}，有 {got:?}"
                );
            }
        }
    }
}

#[test]
fn a_building_without_an_arcade_stays_one_solid_block() {
    for facing in Side::ALL {
        let building = plain(0.0, facing, 9.0);
        let mut app = built(vec![building.clone()]);
        let (_, collider, _) = spawned(&mut app).remove(0);
        let half = collider
            .as_cuboid()
            .expect("沒有騎樓的是一塊方塊")
            .half_extents();
        assert!((half * 2.0).distance(building.size) < 1e-4);
    }
}

/// 頂點的 (位置, 法線, UV)，取整後排序：比對整個 mesh 是哪些方塊組成、各自的 UV
fn vertices(mesh: &Mesh) -> Vec<[i64; 8]> {
    let positions = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(VertexAttributeValues::as_float3)
        .expect("有位置");
    let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
    else {
        panic!("沒有法線");
    };
    let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else {
        panic!("沒有 UV");
    };
    #[allow(clippy::cast_possible_truncation)]
    let round = |v: f32, scale: f32| (v * scale).round() as i64;
    let mut all: Vec<[i64; 8]> = positions
        .iter()
        .zip(normals)
        .zip(uvs)
        .map(|((p, n), uv)| {
            [
                round(p[0], 1e3),
                round(p[1], 1e3),
                round(p[2], 1e3),
                round(n[0], 1.0),
                round(n[1], 1.0),
                round(n[2], 1.0),
                round(uv[0], 1e5),
                round(uv[1], 1e5),
            ]
        })
        .collect();
    all.sort_unstable();
    all
}

/// 一塊方塊的 mesh（相對建築中心），UV 照 uv(位置, 法線)
fn cuboid(min: Vec3, max: Vec3, uv: impl Fn(Vec3, Vec3) -> [f32; 2]) -> Mesh {
    // Cuboid 只記大小、中心在原點，要自己移到位置上
    let mut mesh = Mesh::from(Cuboid::from_corners(min, max)).translated_by((min + max) / 2.0);
    let positions = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(VertexAttributeValues::as_float3)
        .unwrap()
        .to_vec();
    let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
    else {
        panic!("沒有法線");
    };
    let uvs: Vec<[f32; 2]> = positions
        .iter()
        .zip(normals.clone())
        .map(|(p, n)| uv(Vec3::from(*p), Vec3::from(n)))
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh
}

#[test]
fn the_arcaded_mesh_is_the_upper_part_the_ground_floor_and_columns_with_wall_coloured_columns() {
    // 外牆貼圖縱向從建築的地面（相對中心 −7）起算；柱子取純牆色（屋頂那個取樣點），不貼窗戶
    let ground = -7.0;
    let facade = |p: Vec3, n: Vec3| facade_uv(p, n, ground);
    let solid = |_: Vec3, _: Vec3| facade_uv(Vec3::ZERO, Vec3::Y, 0.0);
    for facing in Side::ALL {
        let building = arcaded(0.0, facing, 9.0);
        let arcade = building.arcade().unwrap();
        let origin = building.pos;
        let local = |rect: Rect, bottom: f32, top: f32| {
            (
                Vec3::new(rect.min.x, bottom, rect.min.y) - origin,
                Vec3::new(rect.max.x, top, rect.max.y) - origin,
            )
        };
        let (upper_min, upper_max) = local(building.rect(), ARCADE_HEIGHT, 14.0);
        let (floor_min, floor_max) = local(arcade.ground_floor, 0.0, ARCADE_HEIGHT);
        let mut want = vertices(&cuboid(upper_min, upper_max, facade));
        want.extend(vertices(&cuboid(floor_min, floor_max, facade)));
        for column in &arcade.columns {
            let (min, max) = local(*column, 0.0, ARCADE_HEIGHT);
            want.extend(vertices(&cuboid(min, max, solid)));
        }
        want.sort_unstable();
        let mut app = built(vec![building]);
        let (_, _, handle) = spawned(&mut app).remove(0);
        let world = app.world();
        let mesh = world.resource::<Assets<Mesh>>().get(&handle).unwrap();
        assert_eq!(vertices(mesh), want, "朝 {facing:?}");
    }
}

#[test]
fn arcaded_meshes_are_shared_by_size_and_by_the_side_the_arcade_opens_on() {
    // 朝南與朝北一樣大（寬 9 沿 X），朝東與朝西一樣大（寬 9 沿 Z）
    let mut app = built(vec![
        arcaded(0.0, Side::South, 9.0),
        arcaded(20.0, Side::South, 9.0),
        plain(40.0, Side::South, 9.0),
        arcaded(60.0, Side::North, 9.0),
        arcaded(80.0, Side::East, 9.0),
        plain(100.0, Side::East, 9.0),
        arcaded(120.0, Side::West, 9.0),
    ]);
    let meshes: Vec<Handle<Mesh>> = spawned(&mut app).into_iter().map(|s| s.2).collect();
    assert_eq!(meshes[0], meshes[1], "同尺寸、騎樓在同一面的共用");
    assert_ne!(meshes[0], meshes[2], "同尺寸，一棟有騎樓一棟沒有");
    assert_ne!(meshes[0], meshes[3], "同尺寸，騎樓開在南與北");
    assert_ne!(meshes[4], meshes[5], "同尺寸，朝東一棟有騎樓一棟沒有");
    assert_ne!(meshes[4], meshes[6], "同尺寸，騎樓開在東與西");
}
