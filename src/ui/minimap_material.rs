//! 小地圖的材質：把視野與底圖交給 `assets/shaders/minimap.wgsl`

use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use super::minimap_view::MinimapView;
use crate::world::MapBounds;

/// shader 收到的參數。欄位的順序與型別要和 shader 裡的 `MinimapWindow` 一樣
#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
pub(crate) struct MinimapWindow {
    /// 畫面正中間是世界的哪裡（x, z）
    pub center: Vec2,
    /// 從畫面左緣到右緣、上緣到下緣，在世界裡的位移（公尺）
    pub right: Vec2,
    pub down: Vec2,
    /// 底圖涵蓋的範圍：西北角與大小（公尺）
    pub map_min: Vec2,
    pub map_size: Vec2,
}

impl MinimapWindow {
    pub(crate) fn new(view: MinimapView, bounds: &MapBounds) -> Self {
        let map_min = Vec2::new(bounds.min_x, bounds.min_z);
        Self {
            center: view.center,
            right: view.right,
            down: view.down,
            map_min,
            map_size: Vec2::new(bounds.max_x, bounds.max_z) - map_min,
        }
    }
}

/// 小地圖內容的材質：視野加上底圖
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(crate) struct MinimapMaterial {
    #[uniform(0)]
    pub window: MinimapWindow,
    #[texture(1)]
    #[sampler(2)]
    pub picture: Handle<Image>,
}

impl UiMaterial for MinimapMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/minimap.wgsl".into()
    }
}
