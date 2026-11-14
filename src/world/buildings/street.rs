//! 一般建築（錨點與沿街補滿的街屋）：方塊加外牆貼圖。
//! 幾百棟一起蓋，所以牆面材質依牆色與亮燈分組共用、mesh 依尺寸共用

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::facade::{
    apply_facade_uvs, hash_pick, name_hash, FacadeTextures, FACADE_PALETTE, WALL_ROUGHNESS,
};
use crate::world::{Building, BuildingType, BuildingWindow, PlacedBuilding};

/// 同一種牆色再分幾組：各組夜間亮不亮燈各自決定
pub const LIGHT_GROUPS: u32 = 4;

/// 蓋出每一棟一般建築：位置與大小照地圖資料，牆色與亮燈分組由名稱（建地編號）決定。
/// `Building` 的名字留空，世界名牌才不會替每一棟街屋都掛一塊
pub fn spawn_street_buildings(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    textures: &FacadeTextures,
    buildings: &[PlacedBuilding],
) {
    // (牆色, 亮燈分組) → 材質；尺寸（公分）→ mesh
    let mut walls: HashMap<(u32, u32), Handle<StandardMaterial>> = HashMap::new();
    let mut blocks: HashMap<[i32; 3], Handle<Mesh>> = HashMap::new();
    #[allow(clippy::cast_possible_truncation)]
    let centimetres = |metres: f32| (metres * 100.0).round() as i32;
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
        let size = building.size;
        let block = blocks
            .entry([
                centimetres(size.x),
                centimetres(size.y),
                centimetres(size.z),
            ])
            .or_insert_with(|| {
                let mut mesh = Mesh::from(Cuboid::new(size.x, size.y, size.z));
                apply_facade_uvs(&mut mesh);
                meshes.add(mesh)
            })
            .clone();
        let mut entity = commands.spawn((
            Mesh3d(block),
            MeshMaterial3d(wall),
            Transform::from_translation(building.pos),
            Visibility::default(),
            Collider::cuboid(size.x / 2.0, size.y / 2.0, size.z / 2.0),
            Building {
                name: String::new(),
                building_type: BuildingType::Shop,
            },
        ));
        if first_of_its_wall {
            entity.insert(BuildingWindow::residential());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use bevy::asset::AssetId;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::mesh::VertexAttributeValues;
    use bevy_rapier3d::prelude::Collider;

    use super::*;
    use crate::world::buildings::facade::{
        facade_palette_color, facade_uv, FACADE_PALETTE, WALL_ROUGHNESS,
    };
    use crate::world::{Building, BuildingWindow, Side};

    fn block(name: &str, pos: Vec3, size: Vec3) -> PlacedBuilding {
        PlacedBuilding {
            name: name.to_string(),
            pos,
            size,
            facing: Side::South,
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
    fn each_street_building_is_a_solid_block_of_its_size_with_no_name_tag() {
        let buildings = vec![
            block(
                "甲",
                Vec3::new(10.0, 7.0, -20.0),
                Vec3::new(9.0, 14.0, 12.0),
            ),
            block("乙", Vec3::new(40.0, 10.5, 5.0), Vec3::new(6.0, 21.0, 15.0)),
        ];
        let mut app = built(buildings.clone());
        let world = app.world_mut();
        let mut spawned: Vec<(Vec3, Vec3, String)> = world
            .query::<(&Transform, &Collider, &Building)>()
            .iter(world)
            .map(|(transform, collider, building)| {
                let half = collider.as_cuboid().expect("要是方塊").half_extents();
                (transform.translation, half * 2.0, building.name.clone())
            })
            .collect();
        spawned.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        assert_eq!(spawned.len(), 2);
        for ((pos, size, name), building) in spawned.iter().zip(&buildings) {
            assert_eq!(*pos, building.pos);
            assert_eq!(*size, building.size);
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
            .query::<(&Transform, &Mesh3d)>()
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
            .query::<(&Transform, &MeshMaterial3d<StandardMaterial>)>()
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
            .query::<&MeshMaterial3d<StandardMaterial>>()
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
}
