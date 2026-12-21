//! 推算規則：地面、邊界牆、網格、裁路、建築正面、沿路排點

use bevy::prelude::*;

use super::*;
use crate::world::MapBounds;

/// 不對稱的邊界：中心 (−100, 50)，東西半長 200、南北半長 100
fn bounds() -> MapBounds {
    MapBounds {
        min_x: -300.0,
        max_x: 100.0,
        min_z: -50.0,
        max_z: 150.0,
    }
}

pub(super) fn road(
    street: &str,
    axis: RoadAxis,
    at: f32,
    width: f32,
    from: f32,
    to: f32,
) -> RoadSegmentSpec {
    RoadSegmentSpec {
        street: street.to_string(),
        axis,
        at,
        width,
        from,
        to,
        kind: RoadKind::Asphalt,
        oneway: None,
    }
}

pub(super) fn paved(
    street: &str,
    axis: RoadAxis,
    at: f32,
    width: f32,
    from: f32,
    to: f32,
) -> RoadSegmentSpec {
    RoadSegmentSpec {
        kind: RoadKind::Pedestrian,
        ..road(street, axis, at, width, from, to)
    }
}

// ============================================================================
// 地面、邊界牆、網格
// ============================================================================

#[test]
fn ground_is_centered_on_the_bounds_with_a_100m_margin() {
    let (center, half) = ground_for(&bounds());
    assert_eq!(center, Vec3::new(-100.0, 0.0, 50.0));
    assert_eq!(half, Vec3::new(300.0, 0.1, 200.0));
}

#[test]
fn walls_sit_1m_outside_each_edge_and_overhang_the_corners() {
    let along_z = Vec3::new(0.5, 20.0, 120.0);
    let along_x = Vec3::new(220.0, 20.0, 0.5);
    assert_eq!(
        walls_for(&bounds()),
        [
            WallBox {
                center: Vec3::new(101.0, 10.0, 50.0),
                half_extents: along_z
            },
            WallBox {
                center: Vec3::new(-301.0, 10.0, 50.0),
                half_extents: along_z
            },
            WallBox {
                center: Vec3::new(-100.0, 10.0, 151.0),
                half_extents: along_x
            },
            WallBox {
                center: Vec3::new(-100.0, 10.0, -51.0),
                half_extents: along_x
            },
        ]
    );
}

#[test]
fn grid_starts_at_the_north_west_corner_and_covers_the_bounds() {
    assert_eq!(
        grid_for(&bounds()),
        GridSpec {
            origin: (-300.0, -50.0),
            width: 200,
            height: 100,
            cell_size: 2.0
        }
    );
}

#[test]
fn grid_rounds_up_so_the_far_edge_is_covered() {
    // 5 m 寬要 3 格（2 格只到 4 m）、3 m 深要 2 格
    let grid = grid_for(&MapBounds {
        min_x: 0.0,
        max_x: 5.0,
        min_z: 0.0,
        max_z: 3.0,
    });
    assert_eq!((grid.width, grid.height), (3, 2));
}

// ============================================================================
// 路面矩形、裁路
// ============================================================================

#[test]
fn segment_rect_puts_width_across_and_length_along() {
    assert_eq!(
        segment_rect(&road("直路", RoadAxis::NorthSouth, 10.0, 6.0, -20.0, 30.0)),
        Rect::new(7.0, -20.0, 13.0, 30.0)
    );
    assert_eq!(
        segment_rect(&road("橫街", RoadAxis::EastWest, 10.0, 6.0, -20.0, 30.0)),
        Rect::new(-20.0, 7.0, 30.0, 13.0)
    );
}

#[test]
fn rects_that_only_touch_do_not_overlap() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(rects_overlap(a, Rect::new(9.0, 9.0, 20.0, 20.0)));
    assert!(!rects_overlap(a, Rect::new(10.0, 0.0, 20.0, 10.0)));
    assert!(!rects_overlap(a, Rect::new(0.0, 10.0, 10.0, 20.0)));
    // 只在一個方向上重疊（另一個方向隔開）也不算
    assert!(!rects_overlap(a, Rect::new(5.0, 30.0, 8.0, 40.0)));
    // 0.005 m 的浮點誤差不算重疊
    assert!(!rects_overlap(a, Rect::new(9.995, 0.0, 20.0, 10.0)));
}

#[test]
fn clipping_cuts_only_the_strip_that_reaches_into_the_road() {
    // 東西向的街 Z −5〜5；輪廓 Z 3〜20 伸進去 2 m：整邊退到街的南緣
    let street = [paved("橫街", RoadAxis::EastWest, 0.0, 10.0, -50.0, 50.0)];
    assert_eq!(
        clip_to_roads(Rect::new(-10.0, 3.0, 10.0, 20.0), &street),
        Rect::new(-10.0, 5.0, 10.0, 20.0)
    );
    // 從北邊伸進去的，退到街的北緣
    assert_eq!(
        clip_to_roads(Rect::new(-10.0, -20.0, 10.0, -3.0), &street),
        Rect::new(-10.0, -20.0, 10.0, -5.0)
    );
}

#[test]
fn clipping_works_on_both_sides_of_a_north_south_road() {
    let street = [road("直路", RoadAxis::NorthSouth, 0.0, 10.0, -50.0, 50.0)];
    assert_eq!(
        clip_to_roads(Rect::new(3.0, -10.0, 20.0, 10.0), &street),
        Rect::new(5.0, -10.0, 20.0, 10.0)
    );
    assert_eq!(
        clip_to_roads(Rect::new(-20.0, -10.0, -3.0, 10.0), &street),
        Rect::new(-20.0, -10.0, -5.0, 10.0)
    );
}

#[test]
fn clipping_backs_off_from_the_end_of_a_dead_end_road() {
    // 南北向的路到 Z 5 為止（X −5〜5）；輪廓蓋住路的盡頭 2 m：從盡頭那一邊退，不是從側面切
    let street = [paved("短街", RoadAxis::NorthSouth, 0.0, 10.0, -44.0, 5.0)];
    assert_eq!(
        clip_to_roads(Rect::new(-3.0, 3.0, 3.0, 12.0), &street),
        Rect::new(-3.0, 5.0, 3.0, 12.0)
    );
}

#[test]
fn clipping_handles_a_corner_lot_touching_two_roads() {
    let streets = [
        road("直路", RoadAxis::NorthSouth, 0.0, 10.0, -50.0, 50.0),
        road("橫街", RoadAxis::EastWest, 0.0, 10.0, -50.0, 50.0),
    ];
    // 東南角的輪廓各伸進兩條路 1 m
    assert_eq!(
        clip_to_roads(Rect::new(4.0, 4.0, 30.0, 20.0), &streets),
        Rect::new(5.0, 5.0, 30.0, 20.0)
    );
}

#[test]
fn clipping_leaves_a_clear_footprint_alone() {
    let street = [road("直路", RoadAxis::NorthSouth, 0.0, 10.0, -50.0, 50.0)];
    let rect = Rect::new(5.0, -10.0, 20.0, 10.0);
    assert_eq!(clip_to_roads(rect, &street), rect);
}

#[test]
fn a_footprint_swallowed_by_a_road_ends_up_with_no_area() {
    let street = [road("直路", RoadAxis::NorthSouth, 0.0, 10.0, -50.0, 50.0)];
    let clipped = clip_to_roads(Rect::new(-2.0, 0.0, 2.0, 8.0), &street);
    assert!(
        clipped.width() <= 0.0 || clipped.height() <= 0.0,
        "{clipped:?}"
    );
    // 裁完的東西不能還留在路面上
    assert!(!rects_overlap(clipped, segment_rect(&street[0])));
}

// ============================================================================
// 建築的面
// ============================================================================

#[test]
fn side_directions_and_opposites() {
    assert_eq!(Side::North.outward(), Vec2::new(0.0, -1.0));
    assert_eq!(Side::South.outward(), Vec2::new(0.0, 1.0));
    assert_eq!(Side::West.outward(), Vec2::new(-1.0, 0.0));
    assert_eq!(Side::East.outward(), Vec2::new(1.0, 0.0));
    for side in Side::ALL {
        assert_eq!(side.opposite().outward(), -side.outward());
        assert_eq!(side.opposite().opposite(), side);
    }
}

#[test]
fn yaw_turns_a_south_facing_front_towards_the_side() {
    // 正面在本地 +Z 的東西，轉 yaw 之後正面要朝那一面的外側
    for side in Side::ALL {
        let front = Quat::from_rotation_y(side.yaw()) * Vec3::Z;
        let outward = side.outward();
        assert!(
            front.distance(Vec3::new(outward.x, 0.0, outward.y)) < 1e-5,
            "{side:?}：{front}"
        );
    }
    assert_eq!(Side::South.yaw(), 0.0);
}

/// 寬 20（世界 X）、高 7、深 8（世界 Z）的一棟樓，正面朝 facing
fn placed_facing(facing: Side) -> PlacedBuilding {
    PlacedBuilding {
        name: "測試樓".into(),
        pos: Vec3::new(5.0, 3.5, -9.0),
        size: Vec3::new(20.0, 7.0, 8.0),
        facing,
        front_road: None,
    }
}

#[test]
fn front_size_measures_width_along_the_front_and_depth_away_from_it() {
    for facing in [Side::North, Side::South] {
        assert_eq!(
            placed_facing(facing).front_size(),
            Vec3::new(20.0, 7.0, 8.0)
        );
    }
    for facing in [Side::East, Side::West] {
        assert_eq!(
            placed_facing(facing).front_size(),
            Vec3::new(8.0, 7.0, 20.0)
        );
    }
}

#[test]
fn front_transform_turns_local_front_and_sides_onto_the_walls() {
    // 本地 +Z 半個進深是正面牆的中點、本地 X 半個面寬落在側牆上
    for facing in Side::ALL {
        let building = placed_facing(facing);
        let at = building.front_transform();
        let size = building.front_size();
        assert_eq!(at.translation, building.pos, "{facing:?}");
        let front = at.transform_point(Vec3::Z * size.z / 2.0);
        let expected = building.front_point(0.0);
        assert!(
            Vec2::new(front.x, front.z).distance(expected) < 1e-4,
            "{facing:?}：正面中點 {front}，應在 {expected}"
        );
        let side = at.transform_point(Vec3::X * size.x / 2.0);
        assert!(
            !building
                .rect()
                .inflate(-1e-3)
                .contains(Vec2::new(side.x, side.z))
                && building
                    .rect()
                    .inflate(1e-3)
                    .contains(Vec2::new(side.x, side.z)),
            "{facing:?}：側牆中點 {side} 不在外框邊上"
        );
    }
}

#[test]
fn face_center_is_the_middle_of_that_wall() {
    let rect = Rect::new(0.0, 10.0, 20.0, 16.0);
    assert_eq!(face_center(rect, Side::North), Vec2::new(10.0, 10.0));
    assert_eq!(face_center(rect, Side::South), Vec2::new(10.0, 16.0));
    assert_eq!(face_center(rect, Side::West), Vec2::new(0.0, 13.0));
    assert_eq!(face_center(rect, Side::East), Vec2::new(20.0, 13.0));
}

/// 十字路口：直路（車行道，寬 20）與橫街（車行道，寬 10），加一條在南邊的徒步街
fn crossroads() -> [RoadSegmentSpec; 3] {
    [
        road("直路", RoadAxis::NorthSouth, 0.0, 20.0, -100.0, 100.0),
        road("橫街", RoadAxis::EastWest, 0.0, 10.0, -100.0, 100.0),
        paved("徒步街", RoadAxis::EastWest, 60.0, 10.0, 10.0, 100.0),
    ]
}

#[test]
fn a_building_faces_the_street_it_stands_on() {
    // 只有北面貼著橫街（南緣 Z 5）
    assert_eq!(
        street_side(Rect::new(40.0, 5.0, 60.0, 25.0), &crossroads()),
        Side::North
    );
}

#[test]
fn a_corner_building_faces_the_wider_carriageway() {
    // 轉角：西面貼直路（寬 20）、北面貼橫街（寬 10），都是車行道 → 朝比較寬的直路
    assert_eq!(
        street_side(Rect::new(10.0, 5.0, 30.0, 25.0), &crossroads()),
        Side::West
    );
}

#[test]
fn a_carriageway_beats_a_wider_pedestrian_street() {
    // 北面貼橫街（車行道，寬 10）、南面貼徒步街（寬 10）：車行道優先
    assert_eq!(
        street_side(Rect::new(40.0, 5.0, 60.0, 55.0), &crossroads()),
        Side::North
    );
    // 徒步街加寬到 30 也一樣
    let mut streets = crossroads();
    streets[2].width = 30.0;
    assert_eq!(
        street_side(Rect::new(40.0, 5.0, 60.0, 45.0), &streets),
        Side::North
    );
}

#[test]
fn a_set_back_building_faces_the_nearest_street() {
    // 四面離路都超過 2 m：北面離橫街 15 m、西面離直路 20 m、南面離徒步街 10 m → 朝最近的南面
    assert_eq!(
        street_side(Rect::new(30.0, 20.0, 50.0, 45.0), &crossroads()),
        Side::South
    );
}

#[test]
fn equally_good_sides_follow_a_fixed_order() {
    // 夾在兩條一樣的街中間：北、南條件相同，取排在前面的北面
    let streets = [
        road("北街", RoadAxis::EastWest, -20.0, 10.0, -100.0, 100.0),
        road("南街", RoadAxis::EastWest, 20.0, 10.0, -100.0, 100.0),
    ];
    assert_eq!(
        street_side(Rect::new(-10.0, -15.0, 10.0, 15.0), &streets),
        Side::North
    );
}

#[test]
fn equally_distant_set_back_sides_follow_the_same_order() {
    // 退縮在兩條街中間、離兩邊都是 10 m：沒有一面臨街，北、南一樣近，取排在前面的北面
    let streets = [
        road("北街", RoadAxis::EastWest, -20.0, 10.0, -100.0, 100.0),
        road("南街", RoadAxis::EastWest, 20.0, 10.0, -100.0, 100.0),
    ];
    assert_eq!(
        street_side(Rect::new(-10.0, -5.0, 10.0, 5.0), &streets),
        Side::North
    );
}

#[test]
fn front_point_is_outside_the_front_wall_and_negative_goes_out_the_back() {
    let layout = super::tests::test_layout();
    // 貼路樓朝西：外框 X −43〜−20、Z 5〜20
    let building = layout.building("貼路樓");
    assert_eq!(building.front_point(0.0), Vec2::new(-43.0, 12.5));
    assert_eq!(building.front_point(3.0), Vec2::new(-46.0, 12.5));
    assert_eq!(building.front_point(-1.5), Vec2::new(-18.5, 12.5));
}

// ============================================================================
// 沿路排點
// ============================================================================

#[test]
fn curb_points_alternate_sides_along_the_street() {
    // 東西向的街 X 0〜100、Z −5〜5；間距 40、離立面 1 m：
    // 北側從 1/4 間距起（10、50、90），南側從 3/4 間距起（30、70），兩側錯開
    let street = [paved("橫街", RoadAxis::EastWest, 0.0, 10.0, 0.0, 100.0)];
    let points = curb_points(&street, |_| true, 40.0, 1.0);
    let north_inward = Vec2::new(0.0, 1.0);
    let south_inward = Vec2::new(0.0, -1.0);
    assert_eq!(
        points,
        [
            CurbPoint {
                pos: Vec2::new(10.0, -4.0),
                inward: north_inward
            },
            CurbPoint {
                pos: Vec2::new(50.0, -4.0),
                inward: north_inward
            },
            CurbPoint {
                pos: Vec2::new(90.0, -4.0),
                inward: north_inward
            },
            CurbPoint {
                pos: Vec2::new(30.0, 4.0),
                inward: south_inward
            },
            CurbPoint {
                pos: Vec2::new(70.0, 4.0),
                inward: south_inward
            },
        ]
    );
}

#[test]
fn curb_points_on_a_north_south_street_point_at_its_centerline() {
    let street = [road("直路", RoadAxis::NorthSouth, 20.0, 12.0, 0.0, 40.0)];
    let points = curb_points(&street, |_| true, 40.0, 2.0);
    assert_eq!(
        points,
        [
            CurbPoint {
                pos: Vec2::new(16.0, 10.0),
                inward: Vec2::new(1.0, 0.0)
            },
            CurbPoint {
                pos: Vec2::new(24.0, 30.0),
                inward: Vec2::new(-1.0, 0.0)
            },
        ]
    );
}

#[test]
fn curb_point_yaw_turns_a_front_towards_the_middle_of_the_street() {
    for inward in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
        let point = CurbPoint {
            pos: Vec2::ZERO,
            inward,
        };
        let front = Quat::from_rotation_y(point.yaw()) * Vec3::Z;
        assert!(
            front.distance(Vec3::new(inward.x, 0.0, inward.y)) < 1e-5,
            "{inward}：{front}"
        );
    }
}

#[test]
fn curb_points_skip_junctions_and_unpicked_streets() {
    // 橫街上 X 50 那個點落在直路（X 45〜55）的路面上：不放
    let streets = [
        paved("橫街", RoadAxis::EastWest, 0.0, 10.0, 0.0, 100.0),
        road("直路", RoadAxis::NorthSouth, 50.0, 10.0, -50.0, 50.0),
    ];
    let on_paving = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Pedestrian;
    let xs: Vec<f32> = curb_points(&streets, on_paving, 40.0, 1.0)
        .iter()
        .map(|point| point.pos.x)
        .collect();
    assert_eq!(xs, [10.0, 90.0, 30.0, 70.0]);
    // 只挑車行道時，橫街一個點都不放
    let on_asphalt = curb_points(&streets, |seg| !on_paving(seg), 40.0, 1.0);
    assert!(on_asphalt.iter().all(|point| point.pos.x != 10.0));
    // 直路自己的五個點（西側 Z −40、0、40，東側 Z −20、20）裡，落在橫街路面上的那個（Z 0）不放
    assert_eq!(on_asphalt.len(), 4);
}

#[test]
fn curb_points_skip_the_mouth_of_a_street_that_stops_at_the_curb() {
    // 直路在橫街的兩側路緣各停一段（Z −50〜−5、5〜50），路口那一塊（X 45〜55）不屬於直路的任何一段；
    // 橫街兩側正對著直路的點一樣不放
    let streets = [
        paved("橫街", RoadAxis::EastWest, 0.0, 10.0, 0.0, 100.0),
        road("直路", RoadAxis::NorthSouth, 50.0, 10.0, -50.0, -5.0),
        road("直路", RoadAxis::NorthSouth, 50.0, 10.0, 5.0, 50.0),
    ];
    let on_paving = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Pedestrian;
    // 間距 20：北側 X 5、25、45、65、85，南側 15、35、55、75、95；45 和 55 剛好在直路的路寬邊上，也算
    let xs: Vec<f32> = curb_points(&streets, on_paving, 20.0, 1.0)
        .iter()
        .map(|point| point.pos.x)
        .collect();
    assert_eq!(xs, [5.0, 25.0, 65.0, 85.0, 15.0, 35.0, 75.0, 95.0]);
    // 中線上的點也一樣：10、30、(50)、70、90
    assert_eq!(
        centerline_points(&streets, on_paving, 20.0),
        [
            Vec2::new(10.0, 0.0),
            Vec2::new(30.0, 0.0),
            Vec2::new(70.0, 0.0),
            Vec2::new(90.0, 0.0)
        ]
    );
}

#[test]
fn a_side_street_only_makes_a_junction_on_the_side_it_joins() {
    // 丁字路口：直路只從北邊接到橫街（停在北側路緣 Z −5）。橫街北側正對它的點不放，南側照放
    let streets = [
        paved("橫街", RoadAxis::EastWest, 0.0, 10.0, 0.0, 100.0),
        road("直路", RoadAxis::NorthSouth, 50.0, 10.0, -50.0, -5.0),
    ];
    let on_paving = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Pedestrian;
    let points = curb_points(&streets, on_paving, 20.0, 1.0);
    let north: Vec<f32> = points
        .iter()
        .filter(|point| point.pos.y < 0.0)
        .map(|point| point.pos.x)
        .collect();
    let south: Vec<f32> = points
        .iter()
        .filter(|point| point.pos.y > 0.0)
        .map(|point| point.pos.x)
        .collect();
    assert_eq!(north, [5.0, 25.0, 65.0, 85.0]);
    assert_eq!(south, [15.0, 35.0, 55.0, 75.0, 95.0]);
}

#[test]
fn a_side_street_joining_a_north_south_street_blocks_only_its_own_side() {
    // 換成南北向的直路（X −5〜5），橫街只從西邊接到它的西側路緣：直路西側正對橫街的點不放，東側照放
    let streets = [
        paved("直路", RoadAxis::NorthSouth, 0.0, 10.0, 0.0, 100.0),
        road("橫街", RoadAxis::EastWest, 50.0, 10.0, -50.0, -5.0),
    ];
    let on_paving = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Pedestrian;
    let points = curb_points(&streets, on_paving, 20.0, 1.0);
    let west: Vec<f32> = points
        .iter()
        .filter(|point| point.pos.x < 0.0)
        .map(|point| point.pos.y)
        .collect();
    let east: Vec<f32> = points
        .iter()
        .filter(|point| point.pos.x > 0.0)
        .map(|point| point.pos.y)
        .collect();
    assert_eq!(west, [5.0, 25.0, 65.0, 85.0]);
    assert_eq!(east, [15.0, 35.0, 55.0, 75.0, 95.0]);
}

#[test]
fn a_street_that_stops_short_does_not_make_a_junction() {
    // 直路停在離橫街北緣 10 m 的地方（Z −15），沒有接上：正對著它的點照放
    let streets = [
        paved("橫街", RoadAxis::EastWest, 0.0, 10.0, 0.0, 100.0),
        road("直路", RoadAxis::NorthSouth, 50.0, 10.0, -50.0, -15.0),
    ];
    let on_paving = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Pedestrian;
    assert_eq!(curb_points(&streets, on_paving, 20.0, 1.0).len(), 10);
}

#[test]
fn a_parallel_street_is_not_a_junction() {
    // 兩條平行的南北向路（X 0、X 30）：甲路上 Z 30 附近的點，數字上剛好等於乙路的位置，但平行的路不會交會
    let streets = [
        road("甲路", RoadAxis::NorthSouth, 0.0, 10.0, 0.0, 100.0),
        road("乙路", RoadAxis::NorthSouth, 30.0, 10.0, 0.0, 100.0),
    ];
    let on_first = |seg: &RoadSegmentSpec| seg.street == "甲路";
    // 間距 20：西側 Z 5、25、45、65、85，東側 15、35、55、75、95，一個都不少
    assert_eq!(curb_points(&streets, on_first, 20.0, 1.0).len(), 10);
}

#[test]
fn another_segment_of_the_same_street_is_not_a_junction() {
    // 同一條街的兩段在接縫疊了 4 m（X 38〜42）：第二段北側第一個點在 X 42，落在第一段的路面上，
    // 但那是同一條街，不是路口，照樣放
    let streets = [
        road("橫街", RoadAxis::EastWest, 0.0, 10.0, 0.0, 42.0),
        road("橫街", RoadAxis::EastWest, 0.0, 10.0, 38.0, 80.0),
    ];
    let xs: Vec<f32> = curb_points(&streets, |_| true, 16.0, 1.0)
        .iter()
        .map(|point| point.pos.x)
        .collect();
    assert_eq!(
        xs,
        [4.0, 20.0, 36.0, 12.0, 28.0, 42.0, 58.0, 74.0, 50.0, 66.0]
    );
}

#[test]
fn centerline_points_start_half_a_spacing_in() {
    let streets = [
        paved("橫街", RoadAxis::EastWest, 3.0, 10.0, 0.0, 100.0),
        road("直路", RoadAxis::NorthSouth, 50.0, 10.0, -50.0, 50.0),
    ];
    let on_paving = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Pedestrian;
    // 15、45、75；X 45 剛好在直路的西緣（X 45〜55 的邊上）也算路口裡，不放
    assert_eq!(
        centerline_points(&streets, on_paving, 30.0),
        [Vec2::new(15.0, 3.0), Vec2::new(75.0, 3.0)]
    );
}

#[test]
fn nearest_on_pulls_a_point_onto_the_closest_road() {
    let streets = crossroads();
    // 在街廓裡、離橫街（Z −5〜5）最近：拉到橫街南緣往內 1 m
    assert_eq!(
        nearest_on(Vec2::new(40.0, 12.0), streets.iter().map(segment_rect), 1.0),
        Vec2::new(40.0, 4.0)
    );
    // 已經在路面中間的點不動
    assert_eq!(
        nearest_on(Vec2::new(40.0, 0.0), streets.iter().map(segment_rect), 1.0),
        Vec2::new(40.0, 0.0)
    );
    // 離直路（X −10〜10）最近的拉到直路上
    assert_eq!(
        nearest_on(Vec2::new(14.0, 50.0), streets.iter().map(segment_rect), 1.0),
        Vec2::new(9.0, 50.0)
    );
}

#[test]
fn nearest_on_uses_the_centerline_of_a_road_narrower_than_the_inset() {
    let alley = [paved("窄巷", RoadAxis::EastWest, 0.0, 2.0, 0.0, 50.0)];
    assert_eq!(
        nearest_on(Vec2::new(20.0, 9.0), alley.iter().map(segment_rect), 3.0),
        Vec2::new(20.0, 0.0)
    );
}

#[test]
fn sidewalk_lines_run_down_the_middle_of_each_sidewalk() {
    // 路寬 12（x 4～16）、人行道 2.5：中線在 x 5.25 與 14.75；長 50、間距 24 → 取最接近的等分（兩段，每段 25）
    let streets = [road("直路", RoadAxis::NorthSouth, 10.0, 12.0, 0.0, 50.0)];
    let spec = SectionSpec {
        street: "直路".to_string(),
        sidewalk: Some(2.5),
        bands: None,
    };
    let sections = [resolve_section(&streets[0], Some(&spec))];
    let lines = sidewalk_lines(&streets, &sections, 24.0);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].name, "直路西側#0");
    assert_eq!(
        lines[0].points,
        [
            Vec2::new(5.25, 0.0),
            Vec2::new(5.25, 25.0),
            Vec2::new(5.25, 50.0)
        ]
    );
    assert_eq!(lines[1].name, "直路東側#0");
    assert_eq!(lines[1].points[0], Vec2::new(14.75, 0.0));
}

#[test]
fn sidewalk_lines_on_a_divided_road_use_the_outer_sidewalks() {
    // 中華路那種逐條給的路：路線走兩端的人行道（x 63.55～80.8 的中線 72.175），不走分隔島
    let layout = crate::world::ximending_layout();
    let lines = sidewalk_lines(&layout.segments, &layout.sections, 24.0);
    let zhonghua: Vec<f32> = lines
        .iter()
        .filter(|l| l.name.starts_with("中華路"))
        .map(|l| l.points[0].x)
        .collect();
    assert_eq!(zhonghua.len(), 2);
    assert!((zhonghua[0] - 72.175).abs() < 1e-3, "{zhonghua:?}");
    assert!((zhonghua[1] - 133.425).abs() < 1e-3, "{zhonghua:?}");
}

#[test]
fn sidewalk_lines_on_a_pedestrian_street_sit_a_quarter_width_from_the_facade() {
    // 徒步街寬 10：兩條路線各離中線 2.5 m；比間距短的路段至少有頭尾兩點
    let streets = [paved("橫街", RoadAxis::EastWest, 0.0, 10.0, 0.0, 8.0)];
    let sections = [resolve_section(&streets[0], None)];
    let lines = sidewalk_lines(&streets, &sections, 20.0);
    assert_eq!(lines[0].name, "橫街北側#0");
    assert_eq!(
        lines[0].points,
        [Vec2::new(0.0, -2.5), Vec2::new(8.0, -2.5)]
    );
    assert_eq!(lines[1].name, "橫街南側#0");
    assert_eq!(lines[1].points, [Vec2::new(0.0, 2.5), Vec2::new(8.0, 2.5)]);
}
