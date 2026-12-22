// 小地圖：畫面上的每一點換成世界座標，再到底圖上取顏色；底圖範圍外不畫（露出小地圖的底色）。
// src/ui/minimap_tests.rs 照抄了這裡的換算，改這裡的式子那邊要跟著改

#import bevy_ui::ui_vertex_output::UiVertexOutput

// 欄位的順序與型別要和 Rust 的 MinimapWindow 一樣
struct MinimapWindow {
    // 畫面正中間是世界的哪裡 (x, z)
    center: vec2<f32>,
    // 從畫面左緣到右緣、上緣到下緣，在世界裡的位移（公尺）
    right: vec2<f32>,
    down: vec2<f32>,
    // 底圖涵蓋的範圍：西北角與大小（公尺）
    map_min: vec2<f32>,
    map_size: vec2<f32>,
}

@group(1) @binding(0) var<uniform> minimap: MinimapWindow;
@group(1) @binding(1) var picture: texture_2d<f32>;
@group(1) @binding(2) var picture_sampler: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let offset = in.uv - vec2<f32>(0.5);
    let world = minimap.center + offset.x * minimap.right + offset.y * minimap.down;
    let map_uv = (world - minimap.map_min) / minimap.map_size;
    let colour = textureSample(picture, picture_sampler, map_uv);
    let inside = all(map_uv >= vec2<f32>(0.0)) && all(map_uv <= vec2<f32>(1.0));
    // 節點的圓角（四個角一樣大，取第一個）：四個角上落在圓弧外面的不畫
    let radius = in.border_radius.x;
    let past_corner = max(abs(offset * in.size) - (in.size / 2.0 - vec2<f32>(radius)), vec2<f32>(0.0));
    let in_round_corners = length(past_corner) <= radius;
    return select(vec4<f32>(0.0), colour, inside && in_round_corners);
}
