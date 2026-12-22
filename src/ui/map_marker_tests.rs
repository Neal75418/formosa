//! 大地圖玩家標記的投影（用一張固定的測試邊界，期望值一律寫字面數字）；小地圖的標記在 `minimap_tests`

use std::f32::consts::{FRAC_PI_2, PI};
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiTransform;

use super::components::FullMapPlayerMarker;
use super::fullmap_tests::px;
use super::minimap::update_fullmap;
use crate::player::Player;
use crate::world::MapBounds;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// 測試用的地圖邊界：600 × 300 m，中心 (−100, −50)。
/// 大地圖 1200 × 800 px 用上限 2 px/m，世界原點在 (800, 500)
fn test_bounds() -> MapBounds {
    MapBounds {
        min_x: -400.0,
        max_x: 200.0,
        min_z: -200.0,
        max_z: 100.0,
    }
}

/// 玩家站在 player_pos，跑一次 update，回傳標記容器的 (left, top)
fn player_marker_at(player_pos: Vec3) -> (f32, f32) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(test_bounds())
        .add_systems(Update, update_fullmap);
    app.world_mut()
        .spawn((Player::default(), Transform::from_translation(player_pos)));
    let marker = app
        .world_mut()
        .spawn((Node::default(), Transform::default(), FullMapPlayerMarker))
        .id();
    app.update();
    let node = app.world().get::<Node>(marker).unwrap();
    (px(node.left), px(node.top))
}

#[test]
fn fullmap_marker_projection() {
    // (20, −7) 投影到 (840, 486)，容器左上角再減 (15, 37)；X、Z 不對稱，軸對調會被抓到
    let (left, top) = player_marker_at(Vec3::new(20.0, 0.0, -7.0));
    assert!(approx(left, 825.0) && approx(top, 449.0), "({left}, {top})");
    // 超出範圍時 X 夾在 20〜1180、Y 夾在 20〜780：兩個對角各一點，四個邊都碰到（兩軸範圍不同，對調會紅）
    let (left, top) = player_marker_at(Vec3::new(1000.0, 0.0, 1000.0));
    assert!(
        approx(left, 1165.0) && approx(top, 743.0),
        "({left}, {top})"
    );
    let (left, top) = player_marker_at(Vec3::new(-1000.0, 0.0, -1000.0));
    assert!(approx(left, 5.0) && approx(top, -17.0), "({left}, {top})");
}

/// 玩家旋轉 rotation，跑兩次 update（第一次 dt 是 0；第二次 0.1 s，插值係數 min(10·dt, 1) = 1），回傳箭頭的順時針角度
fn arrow_heading(rotation: Quat) -> f32 {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(test_bounds())
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .add_systems(Update, update_fullmap);
    app.world_mut()
        .spawn((Player::default(), Transform::from_rotation(rotation)));
    let marker = app
        .world_mut()
        .spawn((Node::default(), Transform::default(), FullMapPlayerMarker))
        .id();
    app.update();
    app.update();
    app.world()
        .get::<UiTransform>(marker)
        .unwrap()
        .rotation
        .as_radians()
}

#[test]
fn player_arrow_turns_with_player() {
    // 角色模型正面是本地 +Z（見 update_character_rotation）：往北走時玩家的旋轉是 yaw 180°，箭頭朝上；
    // yaw 90° 面向東，箭頭朝右（順時針 90°）
    let north = arrow_heading(Quat::from_rotation_y(PI));
    assert!(north.abs() < 1e-3, "north={north}");
    let east = arrow_heading(Quat::from_rotation_y(FRAC_PI_2));
    assert!((east - FRAC_PI_2).abs() < 1e-3, "east={east}");
}
