//! 一般建築（錨點與沿街補滿的街屋）：方塊加外牆貼圖，矮的約三成在屋頂加蓋鐵皮屋與水塔。
//! 幾百棟一起蓋，所以牆面材質依牆色與亮燈分組共用、mesh 依尺寸共用

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::arcade::{street_building_collider, street_building_mesh};
use super::facade::{
    hash_pick, name_hash, FacadeTextures, FACADE_PALETTE, FLOOR_HEIGHT, WALL_ROUGHNESS,
};
use crate::world::{face_center, Building, BuildingType, BuildingWindow, PlacedBuilding, Side};

/// 同一種牆色再分幾組：各組夜間亮不亮燈各自決定
pub const LIGHT_GROUPS: u32 = 4;

/// 頂樓加蓋的標記：建築量體的一部分（有碰撞體），不是另一棟建築，所以不掛 `Building`
#[derive(Component)]
pub struct RooftopShed;

/// 頂樓加蓋與水塔擺在哪：相對建築中心，軸向是世界的 X、Z
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RooftopShedPlan {
    /// 加蓋方塊的中心
    pub center: Vec3,
    /// 加蓋方塊的大小（x 沿世界 X、z 沿世界 Z）
    pub size: Vec3,
    /// 水塔座底的中心
    pub tank_base: Vec3,
    /// 鐵皮色（`SHED_COLOURS` 的第幾個）
    pub colour: usize,
}

/// 幾層以下的才加蓋
const SHED_MAX_FLOORS: f32 = 5.0;
/// 十棟裡挑幾棟加蓋（照名稱挑）
const SHED_PICKS_IN_TEN: u32 = 3;
const SHED_HEIGHT: f32 = 3.0;
/// 兩側與背面往內退
const SHED_SETBACK: f32 = 0.5;
/// 正面留成露台：進深的幾分之一
const SHED_TERRACE_SHARE: f32 = 1.0 / 3.0;
/// 水塔中心離加蓋背緣、離沿正面方向座標較大那一端的距離
const TANK_INSET: f32 = 1.0;
const TANK_RADIUS: f32 = 0.6;
const TANK_HEIGHT: f32 = 1.4;
/// 水塔座（寬、高、深）
const TANK_STAND: Vec3 = Vec3::new(1.2, 0.5, 1.2);

/// 鐵皮加蓋的三種顏色：藍、灰白、鏽紅
pub const SHED_COLOURS: [Color; 3] = [
    Color::srgb(0.30, 0.45, 0.62),
    Color::srgb(0.74, 0.74, 0.71),
    Color::srgb(0.56, 0.31, 0.23),
];

/// 這棟一般建築加不加頂樓加蓋、加在哪：5 層以下、照名稱挑約三成
pub fn rooftop_shed(building: &PlacedBuilding) -> Option<RooftopShedPlan> {
    let floors = (building.size.y / FLOOR_HEIGHT).round();
    if floors > SHED_MAX_FLOORS || hash_pick(&building.name, "頂樓加蓋", 10) >= SHED_PICKS_IN_TEN
    {
        return None;
    }
    let facing = building.facing;
    let rect = building.rect();
    let terrace = building.front_size().z * SHED_TERRACE_SHARE;
    let setback = |side: Side| {
        if side == facing {
            terrace
        } else {
            SHED_SETBACK
        }
    };
    let shed = Rect::new(
        rect.min.x + setback(Side::West),
        rect.min.y + setback(Side::North),
        rect.max.x - setback(Side::East),
        rect.max.y - setback(Side::South),
    );
    // 水塔：背緣往正面 1 m、沿著正面方向座標較大的那一端往回 1 m
    let off_back = face_center(shed, facing.opposite()) + facing.outward() * TANK_INSET;
    let tank = match facing {
        Side::North | Side::South => Vec2::new(shed.max.x - TANK_INSET, off_back.y),
        Side::East | Side::West => Vec2::new(off_back.x, shed.max.y - TANK_INSET),
    };
    let roof = building.size.y / 2.0;
    let centre = shed.center();
    let origin = Vec2::new(building.pos.x, building.pos.z);
    let tank = tank - origin;
    Some(RooftopShedPlan {
        center: Vec3::new(
            centre.x - origin.x,
            roof + SHED_HEIGHT / 2.0,
            centre.y - origin.y,
        ),
        size: Vec3::new(shed.width(), SHED_HEIGHT, shed.height()),
        tank_base: Vec3::new(tank.x, roof + SHED_HEIGHT, tank.y),
        colour: hash_pick(&building.name, "鐵皮色", SHED_COLOURS.len() as u32) as usize,
    })
}

/// 水塔：座上放一個不鏽鋼圓柱，合成一個 mesh；原點在座底中心
fn water_tank_mesh() -> Mesh {
    let mut tank = Mesh::from(Cuboid::new(TANK_STAND.x, TANK_STAND.y, TANK_STAND.z))
        .translated_by(Vec3::Y * TANK_STAND.y / 2.0);
    tank.merge(
        &Mesh::from(Cylinder::new(TANK_RADIUS, TANK_HEIGHT))
            .translated_by(Vec3::Y * (TANK_STAND.y + TANK_HEIGHT / 2.0)),
    )
    .expect("方塊與圓柱的頂點屬性一樣");
    tank
}

/// 蓋出每一棟一般建築：位置與大小照地圖資料，牆色與亮燈分組由名稱（建地編號）決定。
/// `Building` 的名字留空，世界名牌才不會替每一棟街屋都掛一塊
pub fn spawn_street_buildings(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    textures: &FacadeTextures,
    buildings: &[PlacedBuilding],
) {
    // (牆色, 亮燈分組) → 材質；(尺寸（公分）, 騎樓開在哪一面) → mesh：
    // 同尺寸的可能一棟有騎樓一棟沒有、或騎樓開在不同面
    let mut walls: HashMap<(u32, u32), Handle<StandardMaterial>> = HashMap::new();
    let mut blocks: HashMap<([i32; 3], Option<Side>), Handle<Mesh>> = HashMap::new();
    let mut rooftop = RooftopAssets::default();
    for building in buildings {
        #[allow(clippy::cast_possible_truncation)]
        let group = (
            name_hash(&building.name) % FACADE_PALETTE.len() as u32,
            hash_pick(&building.name, "亮燈", LIGHT_GROUPS),
        );
        // 每個材質的第一棟負責夜間亮燈（亮燈是改材質，一個材質只能有一個控制者）
        let first_of_its_wall = !walls.contains_key(&group);
        let wall = walls
            .entry(group)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: FACADE_PALETTE[group.0 as usize],
                    base_color_texture: Some(textures.albedo.clone()),
                    emissive_texture: Some(textures.emissive.clone()),
                    emissive: LinearRgba::BLACK,
                    perceptual_roughness: WALL_ROUGHNESS,
                    metallic: 0.0,
                    ..default()
                })
            })
            .clone();
        let arcade_side = building.arcade().map(|arcade| arcade.side);
        let block = blocks
            .entry((centimetres(building.size), arcade_side))
            .or_insert_with(|| meshes.add(street_building_mesh(building)))
            .clone();
        let mut entity = commands.spawn((
            Mesh3d(block),
            MeshMaterial3d(wall),
            Transform::from_translation(building.pos),
            Visibility::default(),
            street_building_collider(building),
            Building {
                name: String::new(),
                building_type: BuildingType::Shop,
            },
        ));
        if first_of_its_wall {
            entity.insert(BuildingWindow::residential());
        }
        if let Some(plan) = rooftop_shed(building) {
            rooftop.spawn_on(&mut entity, &plan, meshes, materials);
        }
    }
}

/// 尺寸換成公分，當共用 mesh 的鍵
#[allow(clippy::cast_possible_truncation)]
fn centimetres(size: Vec3) -> [i32; 3] {
    size.to_array()
        .map(|metres| (metres * 100.0).round() as i32)
}

/// 頂樓加蓋與水塔共用的資產：加蓋的 mesh 依尺寸（公分）、材質依顏色，水塔全部一份
#[derive(Default)]
struct RooftopAssets {
    sheds: HashMap<[i32; 3], Handle<Mesh>>,
    colours: HashMap<usize, Handle<StandardMaterial>>,
    tank: Option<(Handle<Mesh>, Handle<StandardMaterial>)>,
}

impl RooftopAssets {
    /// 在建築上掛加蓋（有碰撞體）與水塔（沒有）兩個子實體
    fn spawn_on(
        &mut self,
        building: &mut EntityCommands,
        plan: &RooftopShedPlan,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        let shed_mesh = self
            .sheds
            .entry(centimetres(plan.size))
            .or_insert_with(|| meshes.add(Cuboid::from_size(plan.size)))
            .clone();
        let metal = self
            .colours
            .entry(plan.colour)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: SHED_COLOURS[plan.colour],
                    perceptual_roughness: 0.6,
                    metallic: 0.3,
                    ..default()
                })
            })
            .clone();
        let (tank_mesh, tank_material) = self
            .tank
            .get_or_insert_with(|| {
                (
                    meshes.add(water_tank_mesh()),
                    materials.add(StandardMaterial {
                        base_color: Color::srgb(0.78, 0.79, 0.80),
                        perceptual_roughness: 0.35,
                        metallic: 0.8,
                        ..default()
                    }),
                )
            })
            .clone();
        building.with_children(|roof| {
            roof.spawn((
                Mesh3d(shed_mesh),
                MeshMaterial3d(metal),
                Transform::from_translation(plan.center),
                Visibility::default(),
                Collider::cuboid(plan.size.x / 2.0, plan.size.y / 2.0, plan.size.z / 2.0),
                RooftopShed,
            ));
            roof.spawn((
                Mesh3d(tank_mesh),
                MeshMaterial3d(tank_material),
                Transform::from_translation(plan.tank_base),
                Visibility::default(),
            ));
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use bevy::asset::AssetId;
    use bevy::camera::primitives::MeshAabb;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::mesh::VertexAttributeValues;
    use bevy_rapier3d::prelude::Collider;

    use super::*;
    use crate::world::buildings::facade::{
        facade_palette_color, facade_uv, FACADE_PALETTE, WALL_ROUGHNESS,
    };
    use crate::world::{collider_bounds, Building, BuildingWindow, FrontRoad, RoadKind, Side};

    fn block(name: &str, pos: Vec3, size: Vec3) -> PlacedBuilding {
        PlacedBuilding {
            name: name.to_string(),
            pos,
            size,
            facing: Side::South,
            front_road: None,
        }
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

    /// 兩百棟不同名字、同樣大小的建築，排成一列
    fn two_hundred() -> Vec<PlacedBuilding> {
        (0..200u8)
            .map(|i| {
                block(
                    &format!("b{i}"),
                    Vec3::new(f32::from(i) * 10.0, 7.0, 0.0),
                    Vec3::new(6.0, 14.0, 12.0),
                )
            })
            .collect()
    }

    #[test]
    fn each_street_building_fills_its_size_with_no_name_tag() {
        // 乙有騎樓：組合碰撞體的外框仍是整個範圍（上半部蓋滿 XZ、一樓的方塊與柱子讓底落到地面）。
        // 方塊伸出範圍時外框會變大；一樓的方塊或柱子少了、或放在範圍裡的錯位置，外框看不出來：
        // 那些由 buildings/arcade_tests（每一塊的位置）與 map_data/tests_arcades（走道、一樓、柱子該在哪）驗
        let mut arcaded = block("乙", Vec3::new(40.0, 10.5, 5.0), Vec3::new(6.0, 21.0, 15.0));
        arcaded.front_road = Some(FrontRoad {
            kind: RoadKind::Asphalt,
            gap: 0.0,
        });
        assert!(arcaded.arcade().is_some());
        let buildings = vec![
            block(
                "甲",
                Vec3::new(10.0, 7.0, -20.0),
                Vec3::new(9.0, 14.0, 12.0),
            ),
            arcaded,
        ];
        let mut app = built(buildings.clone());
        let world = app.world_mut();
        let mut spawned: Vec<(Vec3, Vec3, String)> = world
            .query::<(&Transform, &Collider, &Building)>()
            .iter(world)
            .map(|(transform, collider, building)| {
                let (min, max) = collider_bounds(collider, &GlobalTransform::from(*transform));
                ((min + max) / 2.0, max - min, building.name.clone())
            })
            .collect();
        spawned.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        assert_eq!(spawned.len(), 2);
        for ((pos, size, name), building) in spawned.iter().zip(&buildings) {
            assert!(
                pos.distance(building.pos) < 1e-4,
                "{pos} 應是 {}",
                building.pos
            );
            assert!(
                size.distance(building.size) < 1e-4,
                "{size} 應是 {}",
                building.size
            );
            // 名字留空：世界名牌只替有名字的建築生成
            assert!(name.is_empty(), "{name}");
        }
    }

    #[test]
    fn street_buildings_of_the_same_size_share_a_mesh_with_facade_uvs() {
        let size = Vec3::new(9.0, 14.0, 12.0);
        let mut app = built(vec![
            block("甲", Vec3::new(0.0, 7.0, 0.0), size),
            block("乙", Vec3::new(20.0, 7.0, 0.0), size),
            block("丙", Vec3::new(40.0, 7.0, 0.0), Vec3::new(6.0, 14.0, 12.0)),
        ]);
        let world = app.world_mut();
        let mut handles: Vec<(f32, Handle<Mesh>)> = world
            .query_filtered::<(&Transform, &Mesh3d), With<Building>>()
            .iter(world)
            .map(|(t, m)| (t.translation.x, m.0.clone()))
            .collect();
        handles.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(handles[0].1, handles[1].1, "同樣大小要共用 mesh");
        assert_ne!(handles[0].1, handles[2].1, "不同大小不能共用");
        let meshes = world.resource::<Assets<Mesh>>();
        for (_, handle) in &handles {
            let mesh = meshes.get(handle).unwrap();
            let positions = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .and_then(VertexAttributeValues::as_float3)
                .unwrap();
            let Some(VertexAttributeValues::Float32x3(normals)) =
                mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
            else {
                panic!("沒有法線");
            };
            let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("沒有 UV");
            };
            let min_y = positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
            for ((p, n), uv) in positions.iter().zip(normals).zip(uvs) {
                assert_eq!(*uv, facade_uv(Vec3::from(*p), Vec3::from(*n), min_y));
            }
        }
    }

    #[test]
    fn street_buildings_share_wall_materials_grouped_by_colour_and_lighting() {
        let buildings = two_hundred();
        let mut app = built(buildings.clone());
        let world = app.world_mut();
        let by_x: HashMap<i32, Handle<StandardMaterial>> = world
            .query_filtered::<(&Transform, &MeshMaterial3d<StandardMaterial>), With<Building>>()
            .iter(world)
            .map(|(t, m)| (t.translation.x as i32, m.0.clone()))
            .collect();
        let distinct: HashSet<AssetId<StandardMaterial>> = by_x.values().map(Handle::id).collect();
        // 兩百棟裡，每種牆色配每個亮燈組都出現：亮燈組和牆色互不相干
        assert_eq!(distinct.len(), FACADE_PALETTE.len() * LIGHT_GROUPS as usize);
        let textures = world.resource::<FacadeTextures>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        for building in &buildings {
            let material = materials.get(&by_x[&(building.pos.x as i32)]).unwrap();
            assert_eq!(material.base_color, facade_palette_color(&building.name));
            assert_eq!(material.base_color_texture.as_ref(), Some(&textures.albedo));
            assert_eq!(material.emissive_texture.as_ref(), Some(&textures.emissive));
            assert_eq!(material.emissive, LinearRgba::BLACK);
            assert_eq!(material.perceptual_roughness, WALL_ROUGHNESS);
            assert_eq!(material.metallic, 0.0);
        }
    }

    #[test]
    fn each_wall_material_has_exactly_one_window_light_controller() {
        let mut app = built(two_hundred());
        let world = app.world_mut();
        let all: HashSet<AssetId<StandardMaterial>> = world
            .query_filtered::<&MeshMaterial3d<StandardMaterial>, With<Building>>()
            .iter(world)
            .map(|m| m.0.id())
            .collect();
        let controlled: Vec<AssetId<StandardMaterial>> = world
            .query::<(&BuildingWindow, &MeshMaterial3d<StandardMaterial>)>()
            .iter(world)
            .map(|(_, m)| m.0.id())
            .collect();
        assert!(all.len() > FACADE_PALETTE.len());
        // 夜間亮燈是改材質：同一個材質有兩個控制者會互相蓋掉，沒有控制者的永遠不亮
        assert_eq!(controlled.len(), all.len());
        assert_eq!(controlled.iter().copied().collect::<HashSet<_>>(), all);
    }

    /// 面寬 9、進深 12、高 14（4 層）的一般建築，正面朝 facing
    fn low(name: &str, facing: Side) -> PlacedBuilding {
        let (width, depth) = (9.0, 12.0);
        let size = match facing {
            Side::East | Side::West => Vec3::new(depth, 14.0, width),
            Side::North | Side::South => Vec3::new(width, 14.0, depth),
        };
        PlacedBuilding {
            name: name.to_string(),
            pos: Vec3::new(-30.0, 7.0, 50.0),
            size,
            facing,
            front_road: None,
        }
    }

    /// 名字裡挑得到加蓋的（picked）或挑不到的
    fn names(picked: bool) -> impl Iterator<Item = String> {
        (0..10_000)
            .map(|i| format!("w{i}"))
            .filter(move |n| (hash_pick(n, "頂樓加蓋", 10) < 3) == picked)
    }

    /// 加蓋在世界裡的外框
    fn shed_rect(building: &PlacedBuilding, plan: &RooftopShedPlan) -> Rect {
        let center = building.pos + plan.center;
        Rect::from_center_size(
            Vec2::new(center.x, center.z),
            Vec2::new(plan.size.x, plan.size.z),
        )
    }

    #[test]
    fn about_three_in_ten_low_street_buildings_picked_by_name_get_a_rooftop_shed() {
        for name in names(true).take(20) {
            for floors in 1..=5u8 {
                let mut building = low(&name, Side::South);
                building.size.y = f32::from(floors) * 3.5;
                assert!(rooftop_shed(&building).is_some(), "{name} {floors} 層");
            }
            let mut tall = low(&name, Side::South);
            tall.size.y = 6.0 * 3.5;
            assert_eq!(rooftop_shed(&tall), None, "{name} 6 層不加");
        }
        for name in names(false).take(20) {
            assert_eq!(rooftop_shed(&low(&name, Side::South)), None, "{name}");
        }
        let picked = (0..1000)
            .filter(|i| rooftop_shed(&low(&format!("w{i}"), Side::South)).is_some())
            .count();
        assert!((250..=350).contains(&picked), "一千棟有 {picked} 棟加蓋");
    }

    #[test]
    fn a_rooftop_shed_sits_on_the_roof_back_from_the_front_sides_and_back() {
        let name = names(true).next().unwrap();
        for facing in Side::ALL {
            let building = low(&name, facing);
            let plan = rooftop_shed(&building).unwrap();
            let rect = building.rect();
            let depth = 12.0;
            // 每一面往內退多少：正面退進深的 1/3 當露台，其他三面各 0.5 m
            let setback = |side: Side| if side == facing { depth / 3.0 } else { 0.5 };
            let want = Rect::new(
                rect.min.x + setback(Side::West),
                rect.min.y + setback(Side::North),
                rect.max.x - setback(Side::East),
                rect.max.y - setback(Side::South),
            );
            let got = shed_rect(&building, &plan);
            assert!(
                got.min.distance(want.min) < 1e-4 && got.max.distance(want.max) < 1e-4,
                "朝 {facing:?}：加蓋 {got:?}，應是 {want:?}"
            );
            assert!((plan.size.y - 3.0).abs() < 1e-4, "高 {}", plan.size.y);
            let bottom = plan.center.y - plan.size.y / 2.0;
            assert!(
                (bottom - 7.0).abs() < 1e-4,
                "朝 {facing:?}：底在 {bottom}，屋頂在 7"
            );
        }
    }

    #[test]
    fn the_water_tank_stands_a_metre_in_from_the_shed_back_and_its_far_end() {
        let name = names(true).next().unwrap();
        for facing in Side::ALL {
            let building = low(&name, facing);
            let plan = rooftop_shed(&building).unwrap();
            let shed = shed_rect(&building, &plan);
            let tank = building.pos + plan.tank_base;
            let back = match facing {
                Side::North => shed.max.y - tank.z,
                Side::South => tank.z - shed.min.y,
                Side::West => shed.max.x - tank.x,
                Side::East => tank.x - shed.min.x,
            };
            // 沿著正面的方向：座標較大的那一端
            let far_end = match facing {
                Side::North | Side::South => shed.max.x - tank.x,
                Side::West | Side::East => shed.max.y - tank.z,
            };
            assert!(
                (back - 1.0).abs() < 1e-4 && (far_end - 1.0).abs() < 1e-4,
                "朝 {facing:?}：離背緣 {back}、離遠端 {far_end}"
            );
            let top = plan.center.y + plan.size.y / 2.0;
            assert!((plan.tank_base.y - top).abs() < 1e-4, "水塔座底貼加蓋頂");
        }
    }

    #[test]
    fn a_rooftop_shed_and_water_tank_hang_on_their_building_and_only_the_shed_is_solid() {
        let name = names(true).next().unwrap();
        let building = low(&name, Side::East);
        let plan = rooftop_shed(&building).unwrap();
        let mut app = built(vec![building.clone()]);
        let world = app.world_mut();
        let parent = world
            .query_filtered::<Entity, With<Building>>()
            .single(world)
            .unwrap();
        let children: Vec<(Entity, Transform, bool, Option<Collider>, Handle<Mesh>)> = world
            .query::<(
                Entity,
                &ChildOf,
                &Transform,
                Has<RooftopShed>,
                Option<&Collider>,
                &Mesh3d,
            )>()
            .iter(world)
            .map(|(entity, child_of, t, shed, collider, mesh)| {
                assert_eq!(child_of.parent(), parent);
                (entity, *t, shed, collider.cloned(), mesh.0.clone())
            })
            .collect();
        assert_eq!(children.len(), 2, "加蓋與水塔");
        // mesh 的外框（本地座標）：(最小角, 最大角)
        let bounds = |mesh: &Handle<Mesh>| {
            let aabb = world
                .resource::<Assets<Mesh>>()
                .get(mesh)
                .and_then(MeshAabb::compute_aabb)
                .expect("有頂點");
            (Vec3::from(aabb.min()), Vec3::from(aabb.max()))
        };
        let (_, shed, _, collider, shed_mesh) = children
            .iter()
            .find(|(_, _, shed, ..)| *shed)
            .expect("有加蓋");
        assert_eq!(shed.translation, plan.center);
        let half = collider
            .as_ref()
            .and_then(Collider::as_cuboid)
            .expect("加蓋是實心方塊")
            .half_extents();
        assert!((half * 2.0).distance(plan.size) < 1e-4);
        // 朝東時世界 X（進深那一軸）和 Z 不一樣長：看得到的鐵皮屋要和碰撞體一樣大
        let (min, max) = bounds(shed_mesh);
        assert!(
            min.distance(-plan.size / 2.0) < 1e-4 && max.distance(plan.size / 2.0) < 1e-4,
            "加蓋 mesh 外框 {min}～{max}，應是 ±{}",
            plan.size / 2.0
        );
        let (tank, tank_transform, _, tank_collider, tank_mesh) = children
            .iter()
            .find(|(_, _, shed, ..)| !*shed)
            .expect("有水塔");
        assert_eq!(tank_transform.translation, plan.tank_base);
        assert!(tank_collider.is_none(), "水塔沒有碰撞體");
        // 原點在架子底面中心：架子 0.5 m 高，上面的桶子 1.4 m，寬都是 1.2 m
        let (min, max) = bounds(tank_mesh);
        assert!(
            min.distance(Vec3::new(-0.6, 0.0, -0.6)) < 1e-4
                && max.distance(Vec3::new(0.6, 1.9, 0.6)) < 1e-4,
            "水塔 mesh 外框 {min}～{max}"
        );
        assert!(
            world.get::<Building>(*tank).is_none(),
            "子實體都不掛 Building"
        );
    }

    #[test]
    fn rooftop_sheds_share_meshes_by_size_and_three_metal_colours_and_one_tank() {
        // 兩百棟一樣大，再加一棟面寬不同、挑得到加蓋的
        let mut buildings = two_hundred();
        buildings.push(low(&names(true).next().unwrap(), Side::South));
        let planned = buildings
            .iter()
            .filter(|b| rooftop_shed(b).is_some())
            .count();
        let mut app = built(buildings);
        let world = app.world_mut();
        let sheds: Vec<(AssetId<Mesh>, AssetId<StandardMaterial>)> = world
            .query_filtered::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>), With<RooftopShed>>()
            .iter(world)
            .map(|(m, s)| (m.0.id(), s.0.id()))
            .collect();
        assert_eq!(sheds.len(), planned);
        assert!(planned > 30, "兩百棟只有 {planned} 棟加蓋");
        let meshes: HashSet<_> = sheds.iter().map(|s| s.0).collect();
        let colours: HashSet<_> = sheds.iter().map(|s| s.1).collect();
        assert_eq!(meshes.len(), 2, "同尺寸的加蓋共用 mesh、不同尺寸各一份");
        assert_eq!(colours.len(), 3, "鐵皮三種顏色");
        let tanks: Vec<(AssetId<Mesh>, AssetId<StandardMaterial>)> = world
            .query_filtered::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>), (With<ChildOf>, Without<RooftopShed>)>()
            .iter(world)
            .map(|(m, s)| (m.0.id(), s.0.id()))
            .collect();
        assert_eq!(tanks.len(), planned);
        assert_eq!(tanks.iter().map(|t| t.0).collect::<HashSet<_>>().len(), 1);
        assert_eq!(tanks.iter().map(|t| t.1).collect::<HashSet<_>>().len(), 1);
    }
}
