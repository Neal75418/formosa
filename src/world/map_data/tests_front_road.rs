//! 一般建築記下正面臨的路：排的時候就記，事後用 `front_of` 重算的話，有些轉角的建築會算出別面

use bevy::prelude::*;

use super::blocks::*;
use super::tests_geometry::{paved, road};
use super::*;

const EPS: f32 = 1e-4;

fn outline(id: &str, min_x: f32, min_z: f32, max_x: f32, max_z: f32) -> BuildingOutline {
    BuildingOutline {
        id: id.to_string(),
        rect: Rect::new(min_x, min_z, max_x, max_z),
        levels: Some(4),
    }
}

fn front_road(lots: &[Lot], id: &str) -> Option<FrontRoad> {
    lots.iter()
        .find(|lot| lot.id == id)
        .unwrap_or_else(|| panic!("沒有排出 {id}"))
        .front_road
}

fn assert_road(got: Option<FrontRoad>, kind: RoadKind, gap: f32, what: &str) {
    let road = got.unwrap_or_else(|| panic!("{what}：沒有記下正面臨的路"));
    assert_eq!(road.kind, kind, "{what}");
    assert!(
        (road.gap - gap).abs() < EPS,
        "{what}：距離 {}，應是 {gap}",
        road.gap
    );
}

#[test]
fn street_houses_record_the_road_of_their_facade_line_at_no_distance() {
    // 東西向的車行道（Z −5～5）與南北向的徒步街（X 95～101）；街屋貼著兩側的立面線排
    let segments = vec![
        road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0),
        paved("小巷", RoadAxis::NorthSouth, 98.0, 6.0, -60.0, 60.0),
    ];
    let lots = fill_frontages(&segments, Rect::new(-80.0, -80.0, 140.0, 80.0), &[]);
    for (street, kind) in [("大街", RoadKind::Asphalt), ("小巷", RoadKind::Pedestrian)] {
        let on: Vec<&Lot> = lots
            .iter()
            .filter(|lot| lot.id.starts_with(street))
            .collect();
        assert!(on.len() > 10, "{street} 只排了 {} 間", on.len());
        for lot in on {
            assert_road(lot.front_road, kind, 0.0, &lot.id);
        }
    }
}

#[test]
fn anchors_record_the_road_they_face_and_how_far_back_their_front_is() {
    // 大街的立面線在 Z 5（北側在 Z −5）；小巷的立面線在 X 95
    let segments = vec![
        road("大街", RoadAxis::EastWest, 0.0, 10.0, -60.0, 60.0),
        paved("小巷", RoadAxis::NorthSouth, 98.0, 6.0, -60.0, 60.0),
    ];
    let lots = place_anchors(
        &[
            outline("貼著", -40.0, 5.0, -28.0, 20.0),
            outline("退 1.5", -20.0, 6.5, -8.0, 21.5),
            outline("北側退 2", 0.0, -22.0, 12.0, -7.0),
            outline("臨小巷", 80.0, 30.0, 95.0, 42.0),
            outline("不臨街", 20.0, 30.0, 32.0, 45.0),
        ],
        &segments,
        &[],
        &[],
    );
    assert_road(front_road(&lots, "貼著"), RoadKind::Asphalt, 0.0, "貼著");
    assert_road(
        front_road(&lots, "退 1.5"),
        RoadKind::Asphalt,
        1.5,
        "退 1.5",
    );
    assert_road(
        front_road(&lots, "北側退 2"),
        RoadKind::Asphalt,
        2.0,
        "北側退 2",
    );
    assert_road(
        front_road(&lots, "臨小巷"),
        RoadKind::Pedestrian,
        0.0,
        "臨小巷",
    );
    assert_eq!(front_road(&lots, "不臨街"), None);
}

#[test]
fn an_anchor_facing_a_plaza_records_no_road_even_with_a_pedestrian_street_beside_it() {
    // 北面臨廣場、東面臨徒步街：廣場排在徒步街前面，正面朝廣場，不記路
    let segments = vec![paved("小巷", RoadAxis::NorthSouth, 98.0, 6.0, -60.0, 60.0)];
    let plaza = PlazaPiece {
        owner: "廣場".to_string(),
        rank: 0,
        osm: true,
        fill: 0,
        rect: Rect::new(70.0, 10.0, 95.0, 20.0),
    };
    let lots = place_anchors(
        &[outline("臨廣場", 80.0, 20.0, 95.0, 32.0)],
        &segments,
        &[],
        &[plaza],
    );
    assert_eq!(lots[0].facing, Side::North);
    assert_eq!(lots[0].front_road, None);
}

#[test]
fn landmarks_record_no_front_road() {
    let layout = ximending_layout();
    for landmark in &layout.buildings {
        assert_eq!(landmark.front_road, None, "{}", landmark.name);
    }
}

/// 正面那面牆往外、垂直量到的第一段路：(種類, 距離)。沿著正面取三點（兩端往內 1 cm 與中點），
/// 三點量到的種類與距離都要一樣才回傳（判準不讀記下的欄位）
fn measured_front_road(
    building: &PlacedBuilding,
    segments: &[RoadSegmentSpec],
) -> Option<(RoadKind, f32)> {
    let rect = building.rect();
    let facing = building.facing;
    let out = facing.outward();
    let along = Vec2::new(out.y.abs(), out.x.abs());
    let centre = face_center(rect, facing);
    let half = rect.size().dot(along) / 2.0 - 0.01;
    let mut found: Option<(RoadKind, f32)> = None;
    for offset in [-half, 0.0, half] {
        let point = centre + along * offset;
        // 往外走碰得到的路段：沿正面的方向跨過這個點、整段在正面外側
        let nearest = segments
            .iter()
            .filter_map(|seg| {
                let road = segment_rect(seg);
                let at = point.dot(along);
                let across = road.min.dot(along) <= at && at <= road.max.dot(along);
                let gap = match facing {
                    Side::North => point.y - road.max.y,
                    Side::South => road.min.y - point.y,
                    Side::West => point.x - road.max.x,
                    Side::East => road.min.x - point.x,
                };
                (across && gap > -EPS).then_some((seg.kind, gap.max(0.0)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        match found {
            None => found = Some(nearest),
            Some((kind, gap)) if kind == nearest.0 && (gap - nearest.1).abs() < EPS => {}
            Some(_) => return None,
        }
    }
    found
}

#[test]
fn every_street_building_on_a_carriageway_records_it_and_its_distance_as_measured_on_the_map() {
    // 判準：正面中點 2 m 內有車行道才算臨車行道；距離是正面往外垂直量到路面矩形，整個面寬要一樣
    let layout = ximending_layout();
    let mut on_carriageway = 0;
    for building in &layout.street_buildings {
        let centre = face_center(building.rect(), building.facing);
        let near_carriageway = layout.segments.iter().any(|seg| {
            seg.kind == RoadKind::Asphalt
                && centre.distance(centre.clamp(segment_rect(seg).min, segment_rect(seg).max))
                    <= 2.0
        });
        let recorded_carriageway = building
            .front_road
            .is_some_and(|road| road.kind == RoadKind::Asphalt);
        assert_eq!(
            recorded_carriageway, near_carriageway,
            "{}：記下的 {:?}",
            building.name, building.front_road
        );
        if let Some(road) = building.front_road.filter(|r| r.kind == RoadKind::Asphalt) {
            on_carriageway += 1;
            let (kind, gap) = measured_front_road(building, &layout.segments)
                .unwrap_or_else(|| panic!("{}：正面沒有整面對著同一段路", building.name));
            assert_eq!(kind, RoadKind::Asphalt, "{}", building.name);
            assert!(
                (gap - road.gap).abs() < EPS,
                "{}：記 {}、量到 {gap}",
                building.name,
                road.gap
            );
        }
    }
    assert!(on_carriageway > 250, "只有 {on_carriageway} 棟臨車行道");
}

#[test]
fn street_houses_along_plazas_record_no_road() {
    let layout = ximending_layout();
    let along_plazas: Vec<&PlacedBuilding> = layout
        .street_buildings
        .iter()
        .filter(|b| b.name.starts_with("廣場:"))
        .collect();
    assert!(
        along_plazas.len() >= 4,
        "沿廣場只有 {} 間",
        along_plazas.len()
    );
    for building in along_plazas {
        assert_eq!(building.front_road, None, "{}", building.name);
    }
}
