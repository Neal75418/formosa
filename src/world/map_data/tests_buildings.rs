//! 一般建築的測試：建築輪廓的讀檔檢查、錨點怎麼擺

use bevy::prelude::*;

use super::blocks::*;
use super::tests::{assert_error, test_layout, test_osm, test_own};
use super::tests_geometry::{paved, road};
use super::*;
use crate::world::BAY_WIDTH;

#[test]
fn ximending_has_every_osm_building_outline_inside_the_bounds() {
    let layout = ximending_layout();
    assert_eq!(layout.outlines.len(), 286);
    let area = layout.pedestrian_area();
    for outline in &layout.outlines {
        let rect = outline.rect;
        assert!(
            rect.width() > 0.0 && rect.height() > 0.0,
            "{} 的外接矩形是空的：{rect:?}",
            outline.id
        );
        assert!(
            area.contains(rect.min) && area.contains(rect.max),
            "{} 超出邊界：{rect:?}",
            outline.id
        );
    }
}

#[test]
fn outlines_keep_their_id_rect_and_levels() {
    let layout = test_layout();
    let ids: Vec<&str> = layout.outlines.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["w1", "w2"]);
    assert_eq!(layout.outlines[0].rect, Rect::new(60.0, -40.0, 78.0, -28.0));
    assert_eq!(layout.outlines[0].levels, Some(5));
    assert_eq!(layout.outlines[1].levels, None);
}

#[test]
fn outline_with_an_empty_or_inverted_rect_is_reported() {
    let mut osm = test_osm();
    osm.buildings[0].rect.max_x = osm.buildings[0].rect.min_x;
    assert_error(&osm, &test_own(), "建築輪廓 #0（w1）：min 必須小於 max");
    let mut osm = test_osm();
    osm.buildings[1].rect.min_z = f32::NAN;
    assert_error(&osm, &test_own(), "建築輪廓 #1（w2）：min 必須小於 max");
}

#[test]
fn outline_outside_the_bounds_is_reported() {
    let mut osm = test_osm();
    osm.buildings[1].rect.max_x = 100.5;
    assert_error(&osm, &test_own(), "建築輪廓 #1（w2）：超出邊界");
}

#[test]
fn outline_without_an_id_is_reported() {
    let mut osm = test_osm();
    osm.buildings[0].id = String::new();
    assert_error(&osm, &test_own(), "建築輪廓 #0（）：沒有 id");
}

// ============================================================================
// 錨點
// ============================================================================

fn outline(id: &str, min_x: f32, min_z: f32, max_x: f32, max_z: f32) -> BuildingOutline {
    BuildingOutline {
        id: id.to_string(),
        rect: Rect::new(min_x, min_z, max_x, max_z),
        levels: Some(4),
    }
}

/// 一條東西向的車行道：路面是 Z −5～5，南側的立面線在 Z 5
fn one_street() -> Vec<RoadSegmentSpec> {
    vec![road("大街", RoadAxis::EastWest, 0.0, 10.0, -100.0, 100.0)]
}

fn rects(lots: &[Lot]) -> Vec<(&str, Rect)> {
    lots.iter().map(|lot| (lot.id.as_str(), lot.rect)).collect()
}

#[test]
fn outlines_narrower_than_two_bays_are_not_anchors() {
    let lots = place_anchors(
        &[
            outline("太窄", 0.0, 5.0, 5.9, 25.0),
            outline("夠寬", 10.0, 5.0, 16.4, 14.5),
            // 座標換算留下的誤差：8.9996 要算 9，不是 6
            outline("差一點", 30.0, 5.0, 38.9996, 17.0),
        ],
        &one_street(),
        &[],
        &[],
    );
    // 6.4 × 9.5 取整開間是 6 × 9：正面（北邊，貼著立面線）不動，進深從背面縮
    assert_eq!(
        rects(&lots),
        [
            ("差一點", Rect::new(30.0, 5.0, 39.0, 17.0)),
            ("夠寬", Rect::new(10.0, 5.0, 16.0, 14.0)),
        ]
    );
    assert_eq!(lots[0].facing, Side::North);
}

#[test]
fn anchors_are_cut_back_to_the_facade_line() {
    // 輪廓伸進路面 2 m：裁到立面線，剩下的進深 16 取 15
    let lots = place_anchors(
        &[outline("壓路", 0.0, 3.0, 12.0, 21.0)],
        &one_street(),
        &[],
        &[],
    );
    assert_eq!(rects(&lots), [("壓路", Rect::new(0.0, 5.0, 12.0, 20.0))]);
}

#[test]
fn bigger_outlines_go_first_and_later_ones_give_way_along_the_smaller_overlap() {
    // 小的和大的在 X 方向疊 6 m、Z 方向疊 12 m：小的從 X 方向整邊退到大的旁邊
    let lots = place_anchors(
        &[
            outline("小", 24.0, 8.0, 42.0, 20.0),
            outline("大", 0.0, 5.0, 30.0, 35.0),
        ],
        &one_street(),
        &[],
        &[],
    );
    assert_eq!(
        rects(&lots),
        [
            ("大", Rect::new(0.0, 5.0, 30.0, 35.0)),
            ("小", Rect::new(30.0, 8.0, 42.0, 20.0)),
        ]
    );
}

#[test]
fn same_sized_outlines_are_placed_in_id_order() {
    // 兩個一樣大、互相疊到的輪廓：編號排前面的先放，後面的讓
    let lots = place_anchors(
        &[
            outline("w20", 6.0, 5.0, 18.0, 17.0),
            outline("w10", 0.0, 5.0, 12.0, 17.0),
        ],
        &one_street(),
        &[],
        &[],
    );
    assert_eq!(
        rects(&lots),
        [
            ("w10", Rect::new(0.0, 5.0, 12.0, 17.0)),
            ("w20", Rect::new(12.0, 5.0, 18.0, 17.0)),
        ]
    );
}

#[test]
fn an_outline_covered_by_something_already_there_is_dropped() {
    let landmark = Rect::new(0.0, 5.0, 30.0, 35.0);
    let lots = place_anchors(
        &[
            outline("同一塊", 0.0, 5.0, 30.0, 35.0),
            outline("在裡面", 3.0, 8.0, 27.0, 30.0),
            outline("讓完太窄", 26.0, 5.0, 34.0, 20.0),
            outline("旁邊", 40.0, 5.0, 52.0, 17.0),
        ],
        &one_street(),
        &[landmark],
        &[],
    );
    assert_eq!(rects(&lots), [("旁邊", Rect::new(40.0, 5.0, 52.0, 17.0))]);
}

#[test]
fn trimmed_anchor_keeps_the_side_that_touches_its_neighbour() {
    let neighbour = Rect::new(20.0, 5.0, 40.0, 25.0);
    // 面寬 10.8 取 9：東邊貼著鄰居的留著，縫留在西邊；西邊貼著的反過來
    let lots = place_anchors(
        &[
            outline("東邊貼", 9.2, 5.0, 20.0, 17.0),
            outline("西邊貼", 40.0, 5.0, 50.8, 17.0),
        ],
        &one_street(),
        &[neighbour],
        &[],
    );
    assert_eq!(
        rects(&lots),
        [
            ("東邊貼", Rect::new(11.0, 5.0, 20.0, 17.0)),
            ("西邊貼", Rect::new(40.0, 5.0, 49.0, 17.0)),
        ]
    );
}

#[test]
fn tagged_floors_are_kept_and_untagged_ones_follow_the_street_they_face() {
    let segments = vec![
        road("大街", RoadAxis::EastWest, 0.0, 10.0, -100.0, 100.0),
        paved("徒步街", RoadAxis::EastWest, 100.0, 10.0, -100.0, 100.0),
        road("大道", RoadAxis::EastWest, 300.0, 40.0, -100.0, 100.0),
    ];
    // 每條街南側排 20 棟沒標樓層的（面寬 6、相隔 4），另外 20 棟離所有的路都很遠
    let untagged = |name: &str, front_z: f32| -> Vec<BuildingOutline> {
        (0..20u8)
            .map(|i| {
                let x = -100.0 + f32::from(i) * 10.0;
                BuildingOutline {
                    id: format!("{name}{i}"),
                    rect: Rect::new(x, front_z, x + 6.0, front_z + 9.0),
                    levels: None,
                }
            })
            .collect()
    };
    // 有標的照標的（2 層不在任何預設範圍裡）；標 0 層的當成沒標
    let mut outlines = vec![
        BuildingOutline {
            levels: Some(2),
            ..outline("有標", 150.0, 5.0, 162.0, 17.0)
        },
        BuildingOutline {
            levels: Some(0),
            ..outline("標零", 170.0, 5.0, 182.0, 17.0)
        },
    ];
    outlines.extend(untagged("車行", 5.0));
    outlines.extend(untagged("徒步", 105.0));
    outlines.extend(untagged("大道", 320.0));
    outlines.extend(untagged("巷內", 180.0));
    let lots = place_anchors(&outlines, &segments, &[], &[]);
    assert_eq!(lots.len(), 82);
    let floors_of = |prefix: &str| -> Vec<u32> {
        lots.iter()
            .filter(|lot| lot.id.starts_with(prefix))
            .map(|lot| lot.floors)
            .collect()
    };
    assert_eq!(floors_of("有標"), [2]);
    assert!(
        (4..=8).contains(&floors_of("標零")[0]),
        "{:?}",
        floors_of("標零")
    );
    for (prefix, range) in [
        ("車行", 4..=8),
        ("徒步", 3..=7),
        ("大道", 8..=14),
        ("巷內", 3..=5),
    ] {
        let floors = floors_of(prefix);
        assert!(
            floors.iter().all(|f| range.contains(f)),
            "{prefix}：{floors:?} 不在 {range:?}"
        );
        // 不是每一棟都一樣高
        let distinct: std::collections::BTreeSet<u32> = floors.iter().copied().collect();
        assert!(distinct.len() >= 3, "{prefix}：只有 {distinct:?}");
    }
    // 樓層不跟著牆色走：不臨街的那一組只有三種樓層，同一種牆色裡要有不同的樓層
    let palette = crate::world::FACADE_PALETTE.len() as u32;
    let mut floors_by_colour: std::collections::BTreeMap<u32, std::collections::BTreeSet<u32>> =
        std::collections::BTreeMap::new();
    for lot in lots.iter().filter(|lot| lot.id.starts_with("巷內")) {
        floors_by_colour
            .entry(crate::world::name_hash(&lot.id) % palette)
            .or_default()
            .insert(lot.floors);
    }
    assert!(
        floors_by_colour.values().any(|floors| floors.len() >= 2),
        "{floors_by_colour:?}"
    );
    // 同樣的輸入每次結果都一樣
    assert_eq!(lots, place_anchors(&outlines, &segments, &[], &[]));
}

// ============================================================================
// 沿街補滿
// ============================================================================

const FIELD: Rect = Rect {
    min: Vec2::new(-200.0, -200.0),
    max: Vec2::new(200.0, 200.0),
};

/// 補出來的街屋該守的規矩：不壓路、不壓已佔用的地、不互相重疊、在邊界內、每邊至少 6 m、進深是整開間
fn assert_lots_are_sound(lots: &[Lot], segments: &[RoadSegmentSpec], bounds: Rect, taken: &[Rect]) {
    for (i, lot) in lots.iter().enumerate() {
        let r = lot.rect;
        assert!(
            r.width() >= MIN_LOT_SIDE - 1e-3 && r.height() >= MIN_LOT_SIDE - 1e-3,
            "{} 太小：{r:?}",
            lot.id
        );
        assert!(
            bounds.contains(r.min) && bounds.contains(r.max),
            "{} 超出邊界：{r:?}",
            lot.id
        );
        for seg in segments {
            assert!(
                !rects_overlap(r, segment_rect(seg)),
                "{} 壓到{}：{r:?}",
                lot.id,
                seg.street
            );
        }
        for other in taken {
            assert!(
                !rects_overlap(r, *other),
                "{} 壓到已佔用的 {other:?}：{r:?}",
                lot.id
            );
        }
        for other in &lots[..i] {
            assert!(
                !rects_overlap(r, other.rect),
                "{} 和 {} 重疊：{r:?}、{:?}",
                lot.id,
                other.id,
                other.rect
            );
        }
        let deep = match lot.facing {
            Side::North | Side::South => r.height(),
            Side::West | Side::East => r.width(),
        };
        assert!(
            (deep / BAY_WIDTH - (deep / BAY_WIDTH).round()).abs() < 1e-3,
            "{} 的進深 {deep} 不是整開間",
            lot.id
        );
    }
}

/// 面向 facing 的那些街屋沿街佔掉的區間（照起點排）
fn spans(lots: &[Lot], facing: Side) -> Vec<(f32, f32)> {
    let mut spans: Vec<(f32, f32)> = lots
        .iter()
        .filter(|lot| lot.facing == facing)
        .map(|lot| match facing {
            Side::North | Side::South => (lot.rect.min.x, lot.rect.max.x),
            Side::West | Side::East => (lot.rect.min.y, lot.rect.max.y),
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    spans
}

/// 一串區間是不是一間接一間、剛好從 from 排到 to
fn assert_continuous(spans: &[(f32, f32)], from: f32, to: f32) {
    assert_ne!(spans, [], "{from}～{to} 沒有任何一間");
    assert!(
        (spans[0].0 - from).abs() < 1e-3,
        "第一間從 {} 開始，不是 {from}",
        spans[0].0
    );
    for pair in spans.windows(2) {
        assert!(
            (pair[0].1 - pair[1].0).abs() < 1e-3,
            "{:?} 和 {:?} 中間有縫或重疊",
            pair[0],
            pair[1]
        );
    }
    let end = spans[spans.len() - 1].1;
    assert!((end - to).abs() < 1e-3, "最後一間到 {end}，不是 {to}");
}

#[test]
fn houses_line_both_sides_of_a_street_end_to_end() {
    let segments = vec![road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0)];
    let lots = fill_frontages(&segments, FIELD, &[]);
    assert_lots_are_sound(&lots, &segments, FIELD, &[]);
    // 路北側的街屋朝南、貼著 Z −5 的立面線；南側的朝北、貼著 Z 5
    for lot in &lots {
        match lot.facing {
            Side::South => assert_eq!(lot.rect.max.y, -5.0),
            Side::North => assert_eq!(lot.rect.min.y, 5.0),
            other => panic!("{} 朝 {other:?}", lot.id),
        }
    }
    for facing in [Side::South, Side::North] {
        let spans = spans(&lots, facing);
        assert_continuous(&spans, -60.0, 60.0);
        // 面寬 6／9／12；只有每一側最後那間可以為了填滿多出不到 6 m
        let (last, rest) = spans.split_last().unwrap();
        for (a, b) in rest {
            assert!([6.0, 9.0, 12.0].contains(&(b - a)), "面寬 {}", b - a);
        }
        assert!(
            (6.0..18.0).contains(&(last.1 - last.0)),
            "最後一間面寬 {}",
            last.1 - last.0
        );
        // 不是每一間都一樣寬
        let widths: std::collections::BTreeSet<u32> =
            rest.iter().map(|(a, b)| (b - a) as u32).collect();
        assert!(widths.len() >= 2, "面寬只有 {widths:?}");
    }
    let depths: std::collections::BTreeSet<u32> =
        lots.iter().map(|l| l.rect.height() as u32).collect();
    assert!(
        depths.iter().all(|d| [12, 15, 18].contains(d)) && depths.len() >= 2,
        "進深 {depths:?}"
    );
    // 同樣的輸入每次結果都一樣；編號不重複
    assert_eq!(lots, fill_frontages(&segments, FIELD, &[]));
    let ids: std::collections::BTreeSet<&str> = lots.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids.len(), lots.len());
}

#[test]
fn house_width_is_not_tied_to_its_wall_colour() {
    // 牆色由編號雜湊對色盤的 6 色取餘數；面寬不能用到同一段，不然同一種牆色永遠同一種面寬
    let segments = vec![road("大街", RoadAxis::EastWest, 0.0, 10.0, -190.0, 190.0)];
    let lots = fill_frontages(&segments, FIELD, &[]);
    let mut widths_by_colour: std::collections::BTreeMap<u32, std::collections::BTreeSet<u32>> =
        std::collections::BTreeMap::new();
    for lot in &lots {
        let colour = crate::world::name_hash(&lot.id) % crate::world::FACADE_PALETTE.len() as u32;
        widths_by_colour
            .entry(colour)
            .or_default()
            .insert(lot.rect.width() as u32);
    }
    assert_eq!(
        widths_by_colour.len(),
        crate::world::FACADE_PALETTE.len(),
        "{widths_by_colour:?}"
    );
    for (colour, widths) in &widths_by_colour {
        assert!(widths.len() >= 2, "牆色 {colour} 的街屋面寬只有 {widths:?}");
    }
}

#[test]
fn house_depth_is_not_tied_to_its_width() {
    // 同一側路上的街屋編號只差序號；面寬和進深如果從同一個雜湊各取一段，同一側、同樣寬的會永遠一樣深。
    // 十條各 90 m 的短街（每側十間上下、序號只有一位數）：看「同一側、同樣面寬、至少三間」的每一組
    let segments: Vec<RoadSegmentSpec> = (0..10u8)
        .map(|i| {
            let z = -180.0 + f32::from(i) * 40.0;
            road(
                &format!("第{i}街"),
                RoadAxis::EastWest,
                z,
                10.0,
                -45.0,
                45.0,
            )
        })
        .collect();
    let lots = fill_frontages(&segments, FIELD, &[]);
    let mut depths: std::collections::BTreeMap<(String, u32), Vec<u32>> =
        std::collections::BTreeMap::new();
    for lot in &lots {
        // 編號去掉最後的序號，就是「哪條街的哪一側」
        let side = lot.id.trim_end_matches(char::is_numeric).to_string();
        depths
            .entry((side, lot.rect.width() as u32))
            .or_default()
            .push(lot.rect.height() as u32);
    }
    let groups: Vec<&Vec<u32>> = depths.values().filter(|d| d.len() >= 3).collect();
    let all_same = groups
        .iter()
        .filter(|d| d.iter().all(|x| *x == d[0]))
        .count();
    assert!(groups.len() >= 20, "只有 {} 組", groups.len());
    // 三間以上碰巧都一樣深的機率約一成；綁在一起的話幾乎每一組都一樣
    assert!(
        all_same * 3 < groups.len(),
        "{all_same}／{} 組的進深完全一樣",
        groups.len()
    );
}

#[test]
fn houses_stop_at_the_mouth_of_a_side_street_and_turn_the_corner() {
    // 大街（東西向）和橫街（南北向）十字交叉
    let segments = vec![
        road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0),
        road("橫街", RoadAxis::NorthSouth, 0.0, 8.0, -60.0, 60.0),
    ];
    let lots = fill_frontages(&segments, FIELD, &[]);
    assert_lots_are_sound(&lots, &segments, FIELD, &[]);
    // 大街兩側各被橫街的路口切成兩段，每段都排滿
    for facing in [Side::South, Side::North] {
        let spans = spans(&lots, facing);
        let (west, east): (Vec<_>, Vec<_>) = spans.iter().partition(|s| s.1 <= 0.0);
        assert_continuous(&west, -60.0, -4.0);
        assert_continuous(&east, 4.0, 60.0);
    }
    // 橫街兩側也有街屋（轉角那一塊已經被大街的街屋佔走，從它們後面接著排）
    for facing in [Side::East, Side::West] {
        assert!(
            !spans(&lots, facing).is_empty(),
            "橫街朝 {facing:?} 的一側沒有街屋"
        );
    }
}

#[test]
fn houses_fill_right_up_to_ground_that_is_already_taken() {
    let segments = vec![road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0)];
    // 南側立面線上有一棟已經蓋好的（X 20～35）
    let taken = [Rect::new(20.0, 5.0, 35.0, 25.0)];
    let lots = fill_frontages(&segments, FIELD, &taken);
    assert_lots_are_sound(&lots, &segments, FIELD, &taken);
    let south = spans(&lots, Side::North);
    let (before, after): (Vec<_>, Vec<_>) = south.iter().partition(|s| s.1 <= 20.0);
    assert_continuous(&before, -60.0, 20.0);
    assert_continuous(&after, 35.0, 60.0);
}

#[test]
fn a_gap_too_narrow_for_a_house_is_left_empty() {
    let segments = vec![road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0)];
    // 兩棟之間只剩 5 m
    let taken = [
        Rect::new(-60.0, 5.0, 0.0, 25.0),
        Rect::new(5.0, 5.0, 60.0, 25.0),
    ];
    let lots = fill_frontages(&segments, FIELD, &taken);
    assert_lots_are_sound(&lots, &segments, FIELD, &taken);
    assert_eq!(spans(&lots, Side::North), []);
}

#[test]
fn a_house_is_shallower_where_something_stands_behind_it() {
    let segments = vec![road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0)];
    // 南側立面線後面 10 m 處整排都被佔走：街屋進深只能 9（整開間）
    let behind = [Rect::new(-60.0, 15.0, 60.0, 40.0)];
    let lots = fill_frontages(&segments, FIELD, &behind);
    assert_lots_are_sound(&lots, &segments, FIELD, &behind);
    let south: Vec<&Lot> = lots.iter().filter(|l| l.facing == Side::North).collect();
    assert_ne!(south, Vec::<&Lot>::new());
    for lot in south {
        assert_eq!(lot.rect.height(), 9.0, "{}", lot.id);
    }
    // 後面只剩 5 m 的那一側不蓋
    let too_close = [Rect::new(-60.0, 10.0, 60.0, 40.0)];
    let lots = fill_frontages(&segments, FIELD, &too_close);
    assert_eq!(spans(&lots, Side::North), []);
}

#[test]
fn houses_stay_inside_the_bounds() {
    let segments = vec![road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0)];
    // 邊界在南側立面線後面 8 m：進深只能 6；北側立面線後面只有 4 m：不蓋
    let bounds = Rect::new(-60.0, -9.0, 60.0, 13.0);
    let lots = fill_frontages(&segments, bounds, &[]);
    assert_lots_are_sound(&lots, &segments, bounds, &[]);
    assert_eq!(spans(&lots, Side::South), []);
    let south: Vec<&Lot> = lots.iter().filter(|l| l.facing == Side::North).collect();
    assert_ne!(south, Vec::<&Lot>::new());
    for lot in south {
        assert_eq!(lot.rect.height(), 6.0, "{}", lot.id);
    }
}

#[test]
fn house_floors_follow_the_kind_of_street() {
    let segments = vec![
        road("大街", RoadAxis::EastWest, 0.0, 10.0, -100.0, 100.0),
        paved("徒步街", RoadAxis::EastWest, 100.0, 10.0, -100.0, 100.0),
    ];
    let lots = fill_frontages(&segments, FIELD, &[]);
    assert_lots_are_sound(&lots, &segments, FIELD, &[]);
    for (street, range) in [("大街", 4..=8), ("徒步街", 3..=7)] {
        let floors: Vec<u32> = lots
            .iter()
            .filter(|lot| lot.id.starts_with(street))
            .map(|lot| lot.floors)
            .collect();
        assert!(floors.len() > 10, "{street} 只有 {} 間", floors.len());
        assert!(
            floors.iter().all(|f| range.contains(f)),
            "{street}：{floors:?}"
        );
    }
}

// ============================================================================
// 真實的西門町
// ============================================================================

#[test]
fn ground_kept_clear_around_a_landmark_is_its_back_alley_and_its_forecourt() {
    let segments = one_street();
    // 朝北、正面離立面線（Z 5）還有 12 m 的地標：背面多留一條後巷，正面一路留到立面線
    let set_back = Rect::new(10.0, 17.0, 30.0, 37.0);
    assert_eq!(
        kept_clear_around(set_back, Side::North, &segments),
        Rect::new(10.0, 5.0, 30.0, 37.0 + BACK_ALLEY_WIDTH)
    );
    // 貼著立面線的地標：只多出後巷
    let flush = Rect::new(10.0, 5.0, 30.0, 25.0);
    assert_eq!(
        kept_clear_around(flush, Side::North, &segments),
        Rect::new(10.0, 5.0, 30.0, 25.0 + BACK_ALLEY_WIDTH)
    );
    // 正面離路太遠（超過 25 m）的不留前庭
    let far = Rect::new(10.0, 40.0, 30.0, 60.0);
    assert_eq!(
        kept_clear_around(far, Side::North, &segments),
        Rect::new(10.0, 40.0, 30.0, 60.0 + BACK_ALLEY_WIDTH)
    );
    // 旁邊 1 m 外有一條側街、斜前方 5 m 有一條沒對到正面的短街：前庭還是留到正面正對著的那條街
    let with_side_street = vec![
        road("大街", RoadAxis::EastWest, 0.0, 10.0, -100.0, 100.0),
        road("側街", RoadAxis::NorthSouth, 36.0, 10.0, 5.0, 100.0),
        road("斜對面的短街", RoadAxis::EastWest, 17.5, 5.0, -80.0, 0.0),
    ];
    assert_eq!(
        kept_clear_around(
            Rect::new(10.0, 25.0, 30.0, 45.0),
            Side::North,
            &with_side_street
        ),
        Rect::new(10.0, 5.0, 30.0, 45.0 + BACK_ALLEY_WIDTH)
    );
    // 朝東的：前庭往東、後巷往西
    let ns = vec![road(
        "直街",
        RoadAxis::NorthSouth,
        50.0,
        10.0,
        -100.0,
        100.0,
    )];
    assert_eq!(
        kept_clear_around(Rect::new(20.0, 0.0, 35.0, 20.0), Side::East, &ns),
        Rect::new(20.0 - BACK_ALLEY_WIDTH, 0.0, 45.0, 20.0)
    );
}

#[test]
fn nothing_is_built_between_a_set_back_landmark_and_its_street() {
    let layout = ximending_layout();
    // 這三棟退縮在街廓裡：正面到街上之間要留著，從街上才看得到、走得到
    for name in ["西門紅樓", "台北天后宮", "西門町派出所"] {
        let landmark = layout.building(name);
        let (_, street) = street_front(landmark.rect(), &layout.segments);
        assert!(street.is_none(), "{name} 應該是退縮的");
        let clear = kept_clear_around(landmark.rect(), landmark.facing, &layout.segments);
        assert!(
            clear.width() * clear.height()
                > landmark.rect().width() * landmark.rect().height() + 50.0,
            "{name} 沒有留出前庭：{clear:?}"
        );
        for building in &layout.street_buildings {
            assert!(
                !rects_overlap(clear, building.rect()),
                "{} 蓋在{name}的前庭或後巷",
                building.name
            );
        }
    }
}

#[test]
fn street_buildings_leave_an_alley_behind_every_landmark() {
    let layout = ximending_layout();
    for landmark in &layout.buildings {
        // 背面牆外 0～3 m 的那一條
        let back = landmark.facing.opposite();
        let wall = face_center(landmark.rect(), back);
        let along = Vec2::new(-back.outward().y, back.outward().x);
        let half = (landmark.rect().half_size() * along).length();
        let far = wall + back.outward() * BACK_ALLEY_WIDTH;
        let alley = Rect::from_corners(wall - along * half, far + along * half);
        for building in &layout.street_buildings {
            assert!(
                !rects_overlap(alley, building.rect()),
                "{} 蓋進了{}的後巷",
                building.name,
                landmark.name
            );
        }
    }
}

#[test]
fn ximending_street_buildings_do_not_overlap_anything() {
    let layout = ximending_layout();
    let landmarks: Vec<Rect> = layout.buildings.iter().map(PlacedBuilding::rect).collect();
    let park = layout.footprint("電影公園");
    let area = layout.pedestrian_area();
    let rects: Vec<Rect> = layout
        .street_buildings
        .iter()
        .map(PlacedBuilding::rect)
        .collect();
    for (i, (building, rect)) in layout.street_buildings.iter().zip(&rects).enumerate() {
        let name = &building.name;
        assert!(
            rect.width() >= MIN_LOT_SIDE - 1e-3 && rect.height() >= MIN_LOT_SIDE - 1e-3,
            "{name} 太小：{rect:?}"
        );
        assert!(
            area.contains(rect.min) && area.contains(rect.max),
            "{name} 超出邊界"
        );
        for seg in &layout.segments {
            assert!(
                !rects_overlap(*rect, segment_rect(seg)),
                "{name} 壓到{}",
                seg.street
            );
        }
        for other in landmarks.iter().chain([&park]) {
            assert!(
                !rects_overlap(*rect, *other),
                "{name} 壓到地標或公園 {other:?}"
            );
        }
        for (other, other_rect) in layout.street_buildings[..i].iter().zip(&rects) {
            assert!(
                !rects_overlap(*rect, *other_rect),
                "{name} 和 {} 重疊",
                other.name
            );
        }
    }
    // 棟數釘住：擺放規則或資料一改，這裡會跟著變（錨點的編號是 OpenStreetMap 的 w…／r…；
    // 其餘是沿街與沿廣場的街屋）
    let anchors = layout
        .street_buildings
        .iter()
        .filter(|b| b.name.starts_with('w') || b.name.starts_with('r'))
        .count();
    assert_eq!((anchors, rects.len() - anchors), (129, 241));
}
