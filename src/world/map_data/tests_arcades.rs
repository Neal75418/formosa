//! 騎樓的幾何：哪些建築有、走道、一樓、柱子、地磚各在哪裡

use bevy::prelude::*;

use super::*;
use crate::world::FLOOR_HEIGHT;

const EPS: f32 = 1e-4;

/// 中心 (30, -40)、進深 12 的一棟；寬沿著正面
fn building(
    facing: Side,
    width: f32,
    floors: u32,
    front_road: Option<FrontRoad>,
) -> PlacedBuilding {
    let height = floors as f32 * FLOOR_HEIGHT;
    let size = match facing {
        Side::North | Side::South => Vec3::new(width, height, 12.0),
        Side::West | Side::East => Vec3::new(12.0, height, width),
    };
    PlacedBuilding {
        name: "測試樓".to_string(),
        pos: Vec3::new(30.0, height / 2.0, -40.0),
        size,
        facing,
        front_road,
    }
}

fn carriageway(gap: f32) -> FrontRoad {
    FrontRoad {
        kind: RoadKind::Asphalt,
        gap,
    }
}

fn assert_rect(got: Rect, want: Rect, what: &str) {
    assert!(
        got.min.distance(want.min) < EPS && got.max.distance(want.max) < EPS,
        "{what}：{got:?}，應是 {want:?}"
    );
}

#[test]
fn only_buildings_of_two_floors_or_more_facing_a_carriageway_have_an_arcade() {
    let pedestrian = Some(FrontRoad {
        kind: RoadKind::Pedestrian,
        gap: 0.0,
    });
    for facing in Side::ALL {
        assert!(building(facing, 9.0, 2, Some(carriageway(0.0)))
            .arcade()
            .is_some());
        assert!(building(facing, 9.0, 1, Some(carriageway(0.0)))
            .arcade()
            .is_none());
        assert!(building(facing, 9.0, 4, pedestrian).arcade().is_none());
        assert!(building(facing, 9.0, 4, None).arcade().is_none());
    }
}

#[test]
fn the_walkway_is_the_front_three_and_a_half_metres_and_the_ground_floor_is_the_rest() {
    // 寬 6、深 12，中心 (30, -40)：南北向時 X 27～33、Z −46～−34；東西向時 X 24～36、Z −43～−37
    let cases = [
        (
            Side::North,
            Rect::new(27.0, -46.0, 33.0, -42.5),
            Rect::new(27.0, -42.5, 33.0, -34.0),
        ),
        (
            Side::South,
            Rect::new(27.0, -37.5, 33.0, -34.0),
            Rect::new(27.0, -46.0, 33.0, -37.5),
        ),
        (
            Side::West,
            Rect::new(24.0, -43.0, 27.5, -37.0),
            Rect::new(27.5, -43.0, 36.0, -37.0),
        ),
        (
            Side::East,
            Rect::new(32.5, -43.0, 36.0, -37.0),
            Rect::new(24.0, -43.0, 32.5, -37.0),
        ),
    ];
    for (facing, walkway, ground_floor) in cases {
        let arcade = building(facing, 6.0, 3, Some(carriageway(0.0)))
            .arcade()
            .unwrap();
        assert_rect(arcade.walkway, walkway, &format!("{facing:?} 走道"));
        assert_rect(
            arcade.ground_floor,
            ground_floor,
            &format!("{facing:?} 一樓"),
        );
    }
}

#[test]
fn the_floor_runs_from_the_facade_line_to_the_ground_floor_wall() {
    // 正面退在立面線後 1.5 m：地磚從正面再往外 1.5 m
    let cases = [
        (Side::North, Rect::new(27.0, -47.5, 33.0, -42.5)),
        (Side::South, Rect::new(27.0, -37.5, 33.0, -32.5)),
        (Side::West, Rect::new(22.5, -43.0, 27.5, -37.0)),
        (Side::East, Rect::new(32.5, -43.0, 37.5, -37.0)),
    ];
    for (facing, floor) in cases {
        let set_back = building(facing, 6.0, 3, Some(carriageway(1.5)))
            .arcade()
            .unwrap();
        assert_rect(set_back.floor, floor, &format!("{facing:?} 退後的地磚"));
        let flush = building(facing, 6.0, 3, Some(carriageway(0.0)))
            .arcade()
            .unwrap();
        assert_rect(
            flush.floor,
            flush.walkway,
            &format!("{facing:?} 貼著立面線的地磚"),
        );
    }
}

#[test]
fn columns_stand_in_the_front_row_from_one_side_wall_to_the_other() {
    // 朝北、寬 6：兩根，外緣貼著正面 Z −46，兩端貼著側牆 X 27 與 33
    let north = building(Side::North, 6.0, 3, Some(carriageway(0.0)))
        .arcade()
        .unwrap();
    assert_eq!(north.columns.len(), 2);
    assert_rect(
        north.columns[0],
        Rect::new(27.0, -46.0, 27.5, -45.5),
        "朝北第一根",
    );
    assert_rect(
        north.columns[1],
        Rect::new(32.5, -46.0, 33.0, -45.5),
        "朝北第二根",
    );
    // 朝東、寬 6：外緣貼著正面 X 36，兩端貼著側牆 Z −43 與 −37
    let east = building(Side::East, 6.0, 3, Some(carriageway(0.0)))
        .arcade()
        .unwrap();
    assert_eq!(east.columns.len(), 2);
    assert_rect(
        east.columns[0],
        Rect::new(35.5, -43.0, 36.0, -42.5),
        "朝東第一根",
    );
    assert_rect(
        east.columns[1],
        Rect::new(35.5, -37.5, 36.0, -37.0),
        "朝東第二根",
    );
    // 朝南、朝西：外緣貼著正面 Z −34、X 24
    let south = building(Side::South, 6.0, 3, Some(carriageway(0.0)))
        .arcade()
        .unwrap();
    assert_rect(
        south.columns[0],
        Rect::new(27.0, -34.5, 27.5, -34.0),
        "朝南第一根",
    );
    let west = building(Side::West, 6.0, 3, Some(carriageway(0.0)))
        .arcade()
        .unwrap();
    assert_rect(
        west.columns[0],
        Rect::new(24.0, -43.0, 24.5, -42.5),
        "朝西第一根",
    );
}

#[test]
fn columns_are_evenly_spaced_at_most_six_metres_apart() {
    // 跨數 ⌈(面寬 − 0.5) ÷ 6⌉：6 m 一跨、9 與 12 m 兩跨、15 m 三跨、18 m 三跨、21 m 四跨
    for (width, count) in [
        (6.0, 2),
        (9.0, 3),
        (12.0, 3),
        (15.0, 4),
        (18.0, 4),
        (21.0, 5),
    ] {
        for facing in Side::ALL {
            let arcade = building(facing, width, 3, Some(carriageway(0.0)))
                .arcade()
                .unwrap();
            assert_eq!(arcade.columns.len(), count, "{facing:?} 寬 {width}");
            let along = |rect: Rect| match facing {
                Side::North | Side::South => rect.center().x,
                Side::West | Side::East => rect.center().y,
            };
            let centres: Vec<f32> = arcade.columns.iter().map(|c| along(*c)).collect();
            let step = (width - 0.5) / (count - 1) as f32;
            assert!(step <= 6.0 + EPS, "寬 {width} 柱心距 {step}");
            for pair in centres.windows(2) {
                assert!(
                    ((pair[1] - pair[0]).abs() - step).abs() < EPS,
                    "{facing:?} 寬 {width}：{centres:?}"
                );
            }
            for column in &arcade.columns {
                assert!((column.width() - 0.5).abs() < EPS && (column.height() - 0.5).abs() < EPS);
                assert!(arcade.walkway.contains(column.center()));
            }
        }
    }
}

#[test]
fn ximending_has_an_arcade_on_every_building_of_two_floors_or_more_facing_a_carriageway() {
    // 判準不讀記下的欄位：正面中點 2 m 內有車行道路段、樓高至少兩層
    let layout = ximending_layout();
    let carriageways: Vec<Rect> = layout
        .segments
        .iter()
        .filter(|seg| seg.kind == RoadKind::Asphalt)
        .map(segment_rect)
        .collect();
    let mut with = 0;
    for building in &layout.street_buildings {
        let centre = face_center(building.rect(), building.facing);
        let faces_a_carriageway = carriageways
            .iter()
            .any(|road| centre.distance(centre.clamp(road.min, road.max)) <= 2.0);
        let two_floors = building.size.y >= 2.0 * FLOOR_HEIGHT - 1e-3;
        assert_eq!(
            building.arcade().is_some(),
            faces_a_carriageway && two_floors,
            "{}",
            building.name
        );
        with += usize::from(building.arcade().is_some());
    }
    assert_eq!(with, 273);
    // 地標不做騎樓
    assert!(layout.buildings.iter().all(|b| b.arcade().is_none()));
}

#[test]
fn corner_buildings_keep_the_arcade_on_the_front_they_were_lined_up_on() {
    // 這幾棟事後用 front_of 重算，正面會落在轉角的另一條路上：
    // 康定路、昆明街的會把騎樓開到側面，漢中街徒步段的會多出一條朝北的騎樓
    let layout = ximending_layout();
    let find = |name: &str| {
        layout
            .street_buildings
            .iter()
            .find(|b| b.name == name)
            .unwrap_or_else(|| panic!("沒有 {name}"))
    };
    for name in ["康定路#0西13", "昆明街#1西0"] {
        let arcade = find(name)
            .arcade()
            .unwrap_or_else(|| panic!("{name} 沒有騎樓"));
        assert_eq!(arcade.side, Side::East, "{name}");
    }
    for name in ["漢中街#5西0", "漢中街#5東0"] {
        assert_eq!(find(name).arcade(), None, "{name}");
    }
}
