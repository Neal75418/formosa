//! 道路網格佈局

use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;

use crate::world::constants::{PAVING_LIFT, ROAD_Y};
use crate::world::roads::{spawn_road_segment, RoadType};
use crate::world::{MapLayout, RoadAxis, RoadKind};

/// 路面貼圖的載入設定：重複取樣。路面的 UV 照實際尺寸超出 0～1，
/// 預設的取樣方式遇到超出的部分只會拉長邊緣的像素
fn tiled(settings: &mut ImageLoaderSettings) {
    settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
}

/// 道路材質與道路網格生成
pub(super) fn setup_roads(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    asset_server: &Res<AssetServer>,
    layout: &MapLayout,
) {
    // === 道路材質 (支援貼圖載入) ===

    // 柏油路材質
    let asphalt_texture: Handle<Image> =
        asset_server.load_with_settings("textures/roads/asphalt.jpg", tiled);
    let road_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.15, 0.15, 0.15),
        base_color_texture: Some(asphalt_texture),
        perceptual_roughness: 0.7,
        ..default()
    });

    // 道路標線 (黃線) - 純色即可
    let line_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.8, 0.0), // 黃色
        unlit: true,
        ..default()
    });

    // 徒步區材質 (紅磚鋪石貼圖 - 西門町風格)
    let paving_texture: Handle<Image> =
        asset_server.load_with_settings("textures/roads/paving.jpg", tiled);
    let pedestrian_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.75, 0.55, 0.45), // 暖紅磚色 (貼圖調色)
        base_color_texture: Some(paving_texture),
        perceptual_roughness: 0.8,
        ..default()
    });

    // === 2. 路網：資料檔的每一段路 ===
    for seg in &layout.segments {
        let (material, y, road_type) = match seg.kind {
            RoadKind::Asphalt => (road_mat.clone(), ROAD_Y, RoadType::Asphalt),
            RoadKind::Pedestrian => (
                pedestrian_mat.clone(),
                ROAD_Y + PAVING_LIFT,
                RoadType::Pedestrian,
            ),
        };
        let center = f32::midpoint(seg.from, seg.to);
        let length = seg.to - seg.from;
        let (pos, width_x, width_z) = match seg.axis {
            RoadAxis::NorthSouth => (Vec3::new(seg.at, y, center), seg.width, length),
            RoadAxis::EastWest => (Vec3::new(center, y, seg.at), length, seg.width),
        };
        spawn_road_segment(
            commands,
            meshes,
            materials,
            material,
            line_mat.clone(),
            pos,
            width_x,
            width_z,
            seg.axis,
            road_type,
        );
    }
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
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE))
            .insert_resource(crate::world::ximending_layout());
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
