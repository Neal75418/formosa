//! 道路網格佈局：照拼路面的結果生成每一塊路面與標線，再鋪上徒步廣場

use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;

use crate::world::constants::{PAVING_LIFT, ROAD_Y, SIDEWALK_LIFT};
use crate::world::roads::{
    spawn_lane_arrows, spawn_lane_markings, world_tiled_plane, ArcadeFloor, MarkingMaterials,
};
use crate::world::{MapLayout, PlacedBuilding, SurfaceKind};

/// 柏油每幾公尺鋪一張貼圖
const ASPHALT_TILE: f32 = 4.0;

/// 地磚（人行道、徒步鋪面）每幾公尺鋪一張貼圖
const PAVING_TILE: f32 = 2.0;

/// 路面貼圖的載入設定：重複取樣。路面的 UV 照實際尺寸超出 0～1，
/// 預設的取樣方式遇到超出的部分只會拉長邊緣的像素
fn tiled(settings: &mut ImageLoaderSettings) {
    settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
}

/// 一種路面的材質、高度與貼圖大小（沒貼圖的是純色，UV 用不到）
struct SurfaceLook {
    material: Handle<StandardMaterial>,
    lift: f32,
    tile: f32,
}

/// 道路材質與路面、標線、轉向箭頭、徒步廣場生成
pub(super) fn setup_roads(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    asset_server: &Res<AssetServer>,
    layout: &MapLayout,
) {
    let asphalt_texture: Handle<Image> =
        asset_server.load_with_settings("textures/roads/asphalt.jpg", tiled);
    let paving_texture: Handle<Image> =
        asset_server.load_with_settings("textures/roads/paving.jpg", tiled);
    let mut look = |base_color: Color, texture: Option<&Handle<Image>>, roughness: f32| {
        materials.add(StandardMaterial {
            base_color,
            base_color_texture: texture.cloned(),
            perceptual_roughness: roughness,
            ..default()
        })
    };
    // 柏油；人行道用同一張地磚貼圖調成灰色，和徒步區的暖紅磚分開
    let asphalt = look(Color::srgb(0.15, 0.15, 0.15), Some(&asphalt_texture), 0.7);
    let sidewalk = look(Color::srgb(0.62, 0.62, 0.6), Some(&paving_texture), 0.85);
    let curb = look(Color::srgb(0.72, 0.72, 0.7), None, 0.8);
    let island = look(Color::srgb(0.24, 0.4, 0.2), None, 0.95);
    let paving = look(Color::srgb(0.75, 0.55, 0.45), Some(&paving_texture), 0.8);
    let surface_look = |kind: SurfaceKind| match kind {
        SurfaceKind::Carriageway => SurfaceLook {
            material: asphalt.clone(),
            lift: 0.0,
            tile: ASPHALT_TILE,
        },
        SurfaceKind::Sidewalk => SurfaceLook {
            material: sidewalk.clone(),
            lift: SIDEWALK_LIFT,
            tile: PAVING_TILE,
        },
        SurfaceKind::Curb => SurfaceLook {
            material: curb.clone(),
            lift: SIDEWALK_LIFT,
            tile: PAVING_TILE,
        },
        SurfaceKind::Island => SurfaceLook {
            material: island.clone(),
            lift: SIDEWALK_LIFT,
            tile: PAVING_TILE,
        },
        SurfaceKind::Paving => SurfaceLook {
            material: paving.clone(),
            lift: PAVING_LIFT,
            tile: PAVING_TILE,
        },
    };
    for surface in layout.road_surfaces() {
        let look = surface_look(surface.kind);
        let centre = surface.rect.center();
        commands.spawn((
            Mesh3d(meshes.add(world_tiled_plane(surface.rect, look.tile))),
            MeshMaterial3d(look.material),
            Transform::from_xyz(centre.x, ROAD_Y + look.lift, centre.y),
        ));
    }
    // 徒步廣場鋪和徒步街一樣的鋪面；佈局排的時候已經扣掉路，不會和路面重疊
    let look = surface_look(SurfaceKind::Paving);
    for plaza in &layout.plazas {
        let centre = plaza.rect.center();
        commands.spawn((
            Mesh3d(meshes.add(world_tiled_plane(plaza.rect, look.tile))),
            MeshMaterial3d(look.material.clone()),
            Transform::from_xyz(centre.x, ROAD_Y + look.lift, centre.y),
        ));
    }
    // 騎樓底下從立面線鋪到一樓的牆：和人行道同一個材質、同一個高度，貼圖照世界座標接起來
    let look = surface_look(SurfaceKind::Sidewalk);
    for arcade in layout
        .street_buildings
        .iter()
        .filter_map(PlacedBuilding::arcade)
    {
        let centre = arcade.floor.center();
        commands.spawn((
            Mesh3d(meshes.add(world_tiled_plane(arcade.floor, look.tile))),
            MeshMaterial3d(look.material.clone()),
            Transform::from_xyz(centre.x, ROAD_Y + look.lift, centre.y),
            ArcadeFloor,
        ));
    }

    setup_markings(commands, meshes, materials, layout);
}

/// 標線與轉向箭頭：純色，不受光照影響（夜裡也看得到）
fn setup_markings(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    layout: &MapLayout,
) {
    let marking_materials = MarkingMaterials {
        white: materials.add(StandardMaterial {
            base_color: Color::srgb(0.85, 0.85, 0.82),
            unlit: true,
            ..default()
        }),
        yellow: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.8, 0.0),
            unlit: true,
            ..default()
        }),
    };
    spawn_lane_markings(
        commands,
        meshes,
        &marking_materials,
        ROAD_Y,
        &layout.lane_markings(),
    );
    spawn_lane_arrows(
        commands,
        meshes,
        &marking_materials.white,
        ROAD_Y,
        &layout.lanes.arrows(),
    );
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bevy::asset::LoadState;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::image::{CompressedImageFormats, ImageAddressMode, ImageLoader, ImageSampler};
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    #[test]
    fn textures_on_tiled_road_surfaces_repeat() {
        // 路面的 UV 照實際尺寸超出 0～1（每幾公尺鋪一張）；貼圖要設成重複取樣，
        // 不然超出的部分只會把邊緣的像素拉長：每段路只有一個角落看得到貼圖
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE));
        crate::world::install_map(&mut app);
        app.world_mut()
            .run_system_once(
                |mut commands: Commands,
                 mut meshes: ResMut<Assets<Mesh>>,
                 mut materials: ResMut<Assets<StandardMaterial>>,
                 asset_server: Res<AssetServer>,
                 layout: Res<MapLayout>| {
                    setup_roads(
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                        &asset_server,
                        &layout,
                    );
                },
            )
            .unwrap();

        // 貼了圖、UV 又超出 0～1 的路面，用到哪些貼圖
        let world = app.world_mut();
        let mut surfaces = world.query::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>();
        let meshes = world.resource::<Assets<Mesh>>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let mut textures: Vec<Handle<Image>> = Vec::new();
        for (mesh, material) in surfaces.iter(world) {
            let Some(texture) = materials
                .get(&material.0)
                .and_then(|m| m.base_color_texture.clone())
            else {
                continue;
            };
            let Some(VertexAttributeValues::Float32x2(uvs)) = meshes
                .get(&mesh.0)
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_UV_0))
            else {
                continue;
            };
            let beyond = uvs.iter().flatten().any(|c| c.abs() > 1.001);
            if beyond && !textures.contains(&texture) {
                textures.push(texture);
            }
        }
        assert_eq!(textures.len(), 2, "柏油與徒步鋪面各一張");

        // 真的把檔案載進來，看載好的貼圖怎麼取樣
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            app.update();
            let server = app.world().resource::<AssetServer>();
            let states: Vec<LoadState> = textures
                .iter()
                .map(|handle| server.load_state(handle.id()))
                .collect();
            assert!(
                !states.iter().any(|s| matches!(s, LoadState::Failed(_))),
                "{states:?}"
            );
            if states.iter().all(|s| matches!(s, LoadState::Loaded)) {
                break;
            }
            assert!(Instant::now() < deadline, "貼圖沒載完：{states:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let server = app.world().resource::<AssetServer>();
        let images = app.world().resource::<Assets<Image>>();
        for handle in &textures {
            let path = server.get_path(handle.id());
            let image = images.get(handle).expect("載完了");
            let ImageSampler::Descriptor(sampler) = &image.sampler else {
                panic!("{path:?} 用預設取樣，不會重複");
            };
            assert_eq!(
                (sampler.address_mode_u, sampler.address_mode_v),
                (ImageAddressMode::Repeat, ImageAddressMode::Repeat),
                "{path:?}"
            );
        }
    }
}
