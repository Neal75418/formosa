//! 地圖底圖：開場把地圖資料畫成一張圖，大地圖和小地圖都顯示它
//!
//! 北在上、東在右，和 [`MapProjection`](super::map_projection::MapProjection) 一致

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::core::halve_rgba;
use crate::world::{MapBounds, MapLayout, SurfaceKind};

/// 底圖每公尺幾個像素。大地圖每公尺 2 px，一個 UI px 是兩個實體 px 的螢幕上剛好一比一
pub(crate) const PICTURE_PX_PER_M: f32 = 4.0;

/// 貼圖一共幾層：原圖，加上縮到 1/2、1/4 的兩層。
/// 小地圖拉到最遠時一個 UI px 橫跨 4 個底圖像素，只有原圖的話地圖一轉就閃
const PICTURE_LEVELS: u32 = 3;

/// 底圖上的一種顏色（sRGB）
pub(crate) type Rgb = [u8; 3];

/// 街廓裡沒蓋東西的地
pub(crate) const GROUND: Rgb = [34, 40, 34];
/// 車行道
pub(crate) const CARRIAGEWAY: Rgb = [92, 95, 102];
/// 人行道與路緣石
pub(crate) const WALKWAY: Rgb = [128, 130, 128];
/// 分隔島
pub(crate) const ISLAND: Rgb = [70, 110, 72];
/// 徒步街的鋪面與徒步廣場
pub(crate) const PAVING: Rgb = [170, 148, 112];
/// 一般建築
pub(crate) const BUILDING: Rgb = [60, 66, 78];
/// 地標
pub(crate) const LANDMARK: Rgb = [214, 100, 76];

/// 底圖顏色換成 UI 用的顏色
pub(crate) fn ui_color(rgb: Rgb) -> Color {
    Color::srgb_u8(rgb[0], rgb[1], rgb[2])
}

/// 要畫的一塊：範圍（x 是世界 X、y 是世界 Z）與顏色
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shape {
    pub rect: Rect,
    pub color: Rgb,
}

/// 地圖上要畫的東西，由下往上：徒步廣場、路面、一般建築、地標
pub(crate) fn map_shapes(layout: &MapLayout) -> Vec<Shape> {
    let plazas = layout.plazas.iter().map(|piece| Shape {
        rect: piece.rect,
        color: PAVING,
    });
    let surfaces = layout.road_surfaces().into_iter().map(|surface| Shape {
        rect: surface.rect,
        color: surface_color(surface.kind),
    });
    let buildings = layout.street_buildings.iter().map(|building| Shape {
        rect: building.rect(),
        color: BUILDING,
    });
    let landmarks = layout.buildings.iter().map(|building| Shape {
        rect: building.rect(),
        color: LANDMARK,
    });
    plazas
        .chain(surfaces)
        .chain(buildings)
        .chain(landmarks)
        .collect()
}

/// 路面的顏色
fn surface_color(kind: SurfaceKind) -> Rgb {
    match kind {
        SurfaceKind::Carriageway => CARRIAGEWAY,
        SurfaceKind::Sidewalk | SurfaceKind::Curb => WALKWAY,
        SurfaceKind::Island => ISLAND,
        SurfaceKind::Paving => PAVING,
    }
}

/// 離地圖西北角 offset 公尺的那條邊落在第幾個像素（四捨五入，夾在圖內；轉成整數時負的變 0）。
/// 相鄰的兩塊共用同一條邊，換算後還是同一條：不留縫也不重疊
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn edge(offset: Vec2, limit: UVec2) -> UVec2 {
    let px = (offset * PICTURE_PX_PER_M).round();
    UVec2::new(px.x as u32, px.y as u32).min(limit)
}

/// 畫好的底圖：一列一列由北往南，每個像素 RGBA 四個位元組
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MapPicture {
    pub size: UVec2,
    pub pixels: Vec<u8>,
}

impl MapPicture {
    /// 在邊界那麼大的底色上，照順序把每一塊畫上去（後面的蓋住前面的）
    pub(crate) fn paint(bounds: &MapBounds, shapes: &[Shape]) -> Self {
        let origin = Vec2::new(bounds.min_x, bounds.min_z);
        let extent = Vec2::new(bounds.max_x, bounds.max_z) - origin;
        let size = edge(extent, UVec2::MAX);
        let width = size.x as usize;
        let mut pixels = [GROUND[0], GROUND[1], GROUND[2], 255].repeat(width * size.y as usize);
        for shape in shapes {
            let from = edge(shape.rect.min - origin, size);
            // 邊寫反的矩形（東邊在西邊的西側）什麼都不畫
            let to = edge(shape.rect.max - origin, size).max(from);
            for row in from.y as usize..to.y as usize {
                let start = (row * width + from.x as usize) * 4;
                let end = (row * width + to.x as usize) * 4;
                for pixel in pixels[start..end].as_chunks_mut::<4>().0 {
                    pixel[..3].copy_from_slice(&shape.color);
                }
            }
        }
        Self { size, pixels }
    }

    /// 第 col 欄、第 row 列的顏色
    #[cfg(test)]
    pub(crate) fn at(&self, col: u32, row: u32) -> Rgb {
        let i = (row as usize * self.size.x as usize + col as usize) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    /// 包成貼圖：原圖後面接上縮小的幾層
    pub(crate) fn into_image(self) -> Image {
        let size = self.size;
        // Image::new 要求資料剛好一層，建好後再把縮小層接上去
        let mut image = Image::new(
            Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        let data = image.data.get_or_insert_default();
        let (mut level_start, mut level_size) = (0, size);
        for _ in 1..PICTURE_LEVELS {
            let smaller = halve_rgba(&data[level_start..], level_size.x, level_size.y);
            level_start = data.len();
            level_size /= 2;
            data.extend_from_slice(&smaller);
        }
        image.texture_descriptor.mip_level_count = PICTURE_LEVELS;
        // 像素之間、兩層之間都內插；圖的邊緣不接到另一邊（預設值）
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
        image
    }
}

/// 整張地圖的底圖
pub(crate) fn map_picture(layout: &MapLayout) -> MapPicture {
    MapPicture::paint(&layout.bounds, &map_shapes(layout))
}
