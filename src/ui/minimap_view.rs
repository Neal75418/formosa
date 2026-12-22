//! 小地圖的視野：中心跟著玩家，鏡頭的前方朝上。
//! 世界座標換成小地圖上的位置在這裡算（標記用）；`assets/shaders/minimap.wgsl` 反過來，
//! 從畫面上的位置找世界座標再取樣底圖

use bevy::prelude::*;

use super::constants::MINIMAP_CONTENT_SIZE;

/// 小地圖內容的大小（px）
pub(crate) const MINIMAP_SIZE: Vec2 = Vec2::splat(MINIMAP_CONTENT_SIZE);

/// 小地圖可以切換的比例（每公尺幾 px），由遠到近
pub(crate) const MINIMAP_SCALES: [f32; 3] = [1.0, 1.5, 2.5];

/// 開場用第幾個比例
pub(crate) const DEFAULT_MINIMAP_SCALE: usize = 1;

/// 小地圖現在看到的範圍
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub(crate) struct MinimapView {
    /// 畫面正中間是世界的哪裡（x 是世界 X、y 是世界 Z）
    pub center: Vec2,
    /// 從畫面左緣到右緣，在世界裡的位移（公尺）
    pub right: Vec2,
    /// 從畫面上緣到下緣，在世界裡的位移（公尺）
    pub down: Vec2,
}

impl Default for MinimapView {
    /// 還沒有玩家和鏡頭時：世界原點在正中間、北方朝上、開場的比例
    fn default() -> Self {
        Self::new(
            Vec2::ZERO,
            Rot2::IDENTITY,
            MINIMAP_SCALES[DEFAULT_MINIMAP_SCALE],
        )
    }
}

impl MinimapView {
    /// 中心在 center、畫面上方是 heading（北為 0、順時針）、每公尺 px_per_m px
    pub(crate) fn new(center: Vec2, heading: Rot2, px_per_m: f32) -> Self {
        let across = MINIMAP_SIZE.x / px_per_m;
        Self {
            center,
            right: heading * Vec2::X * across,
            down: heading * Vec2::Y * across,
        }
    }

    /// 世界的 (x, z) 在畫面上的 uv；不在畫面裡時超出 0..1
    pub(crate) fn uv_of(self, world: Vec2) -> Vec2 {
        let offset = world - self.center;
        Vec2::new(
            offset.dot(self.right) / self.right.length_squared(),
            offset.dot(self.down) / self.down.length_squared(),
        ) + 0.5
    }

    /// 世界的 (x, z) 在小地圖內容裡的位置（px，左上為原點）
    pub(crate) fn place(self, world: Vec2) -> Vec2 {
        self.uv_of(world) * MINIMAP_SIZE
    }

    /// 世界裡的方向（x 是世界 X、y 是世界 Z）在畫面上指向哪裡（x 往右、y 往下），長度不變
    pub(crate) fn screen_direction(self, direction: Vec2) -> Vec2 {
        // right 和 down 互相垂直、一樣長：各自內積就是畫面上的 x、y，再除掉那個長度
        Vec2::new(direction.dot(self.right), direction.dot(self.down)) / self.right.length()
    }

    /// 北方在畫面上的方向（單位向量，x 往右、y 往下）
    pub(crate) fn north(self) -> Vec2 {
        self.screen_direction(Vec2::NEG_Y)
    }
}

/// 在離邊 margin 的框外的位置，沿著它和正中間的連線拉回框上；框內的不動
pub(crate) fn clamp_to_rim(pos: Vec2, margin: f32) -> Vec2 {
    let middle = MINIMAP_SIZE / 2.0;
    let reach = middle - margin;
    let offset = pos - middle;
    let over = (offset.abs() / reach).max_element();
    if over <= 1.0 {
        pos
    } else {
        middle + offset / over
    }
}

/// 從正中間往 direction 走，碰到離邊 margin 的框的那一點
pub(crate) fn on_rim(direction: Vec2, margin: f32) -> Vec2 {
    let middle = MINIMAP_SIZE / 2.0;
    let reach = middle - margin;
    middle + direction / (direction.abs() / reach).max_element()
}

/// 按 + 或 − 之後用第幾個比例：+ 拉近、− 拉遠，到頭就停
pub(crate) fn next_scale(current: usize, zoom_in: bool) -> usize {
    if zoom_in {
        (current + 1).min(MINIMAP_SCALES.len() - 1)
    } else {
        current.saturating_sub(1)
    }
}
