//! 小地圖視野的測試：世界和畫面怎麼互換、邊框上的位置、比例怎麼切

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use super::map_projection::heading;
use super::minimap_view::{
    clamp_to_rim, next_scale, on_rim, MinimapView, DEFAULT_MINIMAP_SCALE, MINIMAP_SCALES,
};

const PLAYER: Vec2 = Vec2::new(-20.0, 88.0);

fn close(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-3
}

/// 鏡頭朝北、每公尺 1.5 px
fn facing_north() -> MinimapView {
    MinimapView::new(PLAYER, Rot2::IDENTITY, 1.5)
}

#[test]
fn the_player_is_in_the_middle() {
    for view in [
        facing_north(),
        MinimapView::new(PLAYER, Rot2::radians(1.0), 2.5),
    ] {
        assert!(close(view.place(PLAYER), Vec2::splat(150.0)), "{view:?}");
        assert!(close(view.uv_of(PLAYER), Vec2::splat(0.5)), "{view:?}");
    }
}

#[test]
fn facing_north_puts_north_up_and_east_right() {
    let view = facing_north();
    // 往北 40 m：在正中間上方 60 px
    let north = view.place(PLAYER + Vec2::new(0.0, -40.0));
    assert!(close(north, Vec2::new(150.0, 90.0)), "{north}");
    // 往東 20 m：右邊 30 px
    let east = view.place(PLAYER + Vec2::new(20.0, 0.0));
    assert!(close(east, Vec2::new(180.0, 150.0)), "{east}");
    assert!(close(view.north(), Vec2::NEG_Y), "{}", view.north());
}

#[test]
fn what_the_camera_looks_at_is_up() {
    // 鏡頭朝東：東邊在上、南邊在右、北方指向畫面左邊
    let east = MinimapView::new(PLAYER, Rot2::radians(FRAC_PI_2), 1.5);
    let ahead = east.place(PLAYER + Vec2::new(40.0, 0.0));
    assert!(close(ahead, Vec2::new(150.0, 90.0)), "{ahead}");
    let south = east.place(PLAYER + Vec2::new(0.0, 20.0));
    assert!(close(south, Vec2::new(180.0, 150.0)), "{south}");
    assert!(close(east.north(), Vec2::NEG_X), "{}", east.north());

    // 斜的方向也一樣：鏡頭朝哪裡，那個方向的東西就在正上方
    for direction in [Vec3::new(-3.0, 0.0, 4.0), Vec3::new(1.0, 0.0, 1.0)] {
        let view = MinimapView::new(PLAYER, heading(direction), 1.0);
        let step = Vec2::new(direction.x, direction.z).normalize() * 50.0;
        let ahead = view.place(PLAYER + step);
        assert!(close(ahead, Vec2::new(150.0, 100.0)), "{direction} {ahead}");
    }
}

#[test]
fn the_scale_sets_how_far_the_minimap_sees() {
    // 300 px 寬：每公尺 1、1.5、2.5 px 各看得到 300、200、120 m
    for (px_per_m, across) in [(1.0, 300.0), (1.5, 200.0), (2.5, 120.0)] {
        let view = MinimapView::new(PLAYER, Rot2::radians(0.7), px_per_m);
        assert!((view.right.length() - across).abs() < 1e-3, "{view:?}");
        assert!((view.down.length() - across).abs() < 1e-3, "{view:?}");
        assert!(view.right.dot(view.down).abs() < 1e-3, "{view:?}");
        // 往畫面右邊走半個畫面寬，剛好到右緣中點；往下走半個到下緣中點
        let right = view.place(PLAYER + view.right / 2.0);
        assert!(close(right, Vec2::new(300.0, 150.0)), "{right}");
        let bottom = view.place(PLAYER + view.down / 2.0);
        assert!(close(bottom, Vec2::new(150.0, 300.0)), "{bottom}");
    }
}

#[test]
fn the_default_view_is_north_up_at_the_default_scale() {
    assert_eq!(
        MinimapView::default(),
        MinimapView::new(Vec2::ZERO, Rot2::IDENTITY, 1.5)
    );
}

#[test]
fn directions_turn_with_the_view_and_keep_their_length() {
    // 鏡頭朝北：世界的方向照原樣（北朝上、東朝右）
    let north_up = facing_north();
    assert!(close(north_up.screen_direction(Vec2::NEG_Y), Vec2::NEG_Y));
    assert!(close(north_up.screen_direction(Vec2::X), Vec2::X));
    // 鏡頭朝東：往東是畫面的上方、往南是右方
    let east_up = MinimapView::new(PLAYER, Rot2::radians(FRAC_PI_2), 2.5);
    assert!(close(east_up.screen_direction(Vec2::X), Vec2::NEG_Y));
    assert!(close(east_up.screen_direction(Vec2::Y), Vec2::X));
    // 長度不跟著比例變
    let long = east_up.screen_direction(Vec2::new(3.0, 0.0));
    assert!(close(long, Vec2::new(0.0, -3.0)), "{long}");
}

#[test]
fn points_outside_are_pulled_back_to_the_rim_towards_the_middle() {
    // 框內的不動
    let inside = Vec2::new(40.0, 260.0);
    assert_eq!(clamp_to_rim(inside, 10.0), inside);
    // 正右方很遠：停在右邊的框上、高度不變
    let right = clamp_to_rim(Vec2::new(900.0, 150.0), 10.0);
    assert!(close(right, Vec2::new(290.0, 150.0)), "{right}");
    // 右上方、比較偏上：停在上邊的框上，方向不變（往右 1、往上 2）
    let up_right = clamp_to_rim(Vec2::new(350.0, -250.0), 10.0);
    assert!(close(up_right, Vec2::new(220.0, 10.0)), "{up_right}");
    // 左下角的方向：停在角上
    let corner = clamp_to_rim(Vec2::new(-350.0, 650.0), 10.0);
    assert!(close(corner, Vec2::new(10.0, 290.0)), "{corner}");
}

#[test]
fn on_rim_follows_the_direction_to_the_frame() {
    assert!(close(on_rim(Vec2::NEG_Y, 12.0), Vec2::new(150.0, 12.0)));
    assert!(close(on_rim(Vec2::X, 12.0), Vec2::new(288.0, 150.0)));
    // 往左下 45°：碰到左下角
    let corner = on_rim(Vec2::new(-1.0, 1.0), 12.0);
    assert!(close(corner, Vec2::new(12.0, 288.0)), "{corner}");
    // 長度不影響
    assert!(close(
        on_rim(Vec2::new(0.0, -0.01), 12.0),
        Vec2::new(150.0, 12.0)
    ));
}

#[test]
fn plus_zooms_in_and_minus_zooms_out_until_the_end() {
    assert_eq!(MINIMAP_SCALES[DEFAULT_MINIMAP_SCALE], 1.5);
    assert!(MINIMAP_SCALES.is_sorted());
    assert_eq!(next_scale(1, true), 2);
    assert_eq!(next_scale(2, true), 2);
    assert_eq!(next_scale(1, false), 0);
    assert_eq!(next_scale(0, false), 0);
}
