//! 路段交會的判定：讀檔時擋掉判不出主路、交會路的形狀

use super::tests::assert_osm_error;
use super::tests_geometry::{paved, road};
use super::*;

use RoadAxis::{EastWest as EW, NorthSouth as NS};

#[test]
fn an_l_shaped_corner_is_rejected() {
    // 兩段都停在路口方塊中間
    let segments = [
        road("甲路", NS, 0.0, 12.0, -50.0, 0.0),
        road("乙街", EW, 0.0, 12.0, 0.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap_err(),
        ["路段 #0（甲路）和路段 #1（乙街）交會成 L 字轉角，兩段都沒有蓋住整個路口"]
    );
}

#[test]
fn a_road_stopping_in_the_middle_of_another_is_rejected() {
    let segments = [
        road("甲路", NS, 0.0, 12.0, -50.0, 50.0),
        road("乙街", EW, 0.0, 12.0, 0.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap_err(),
        ["路段 #1（乙街）停在路段 #0（甲路）的路面中間"]
    );
}

#[test]
fn a_carriageway_stopping_inside_a_pedestrian_street_is_rejected() {
    // 車行道和徒步街交會時車行道是主路，它要蓋住整個路口
    let segments = [
        road("甲路", NS, 0.0, 12.0, -50.0, 0.0),
        paved("步道", EW, 0.0, 10.0, -50.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap_err(),
        ["路段 #0（甲路）停在路段 #1（步道）的路面中間"]
    );
}

#[test]
fn a_road_ending_on_the_facade_of_a_road_that_stops_short_is_an_l_corner() {
    // 乙街停在甲路的東側立面線（x 6），但甲路往南只到 z 2，沒有蓋住乙街的路寬（z −6～6）
    let segments = [
        road("甲路", NS, 0.0, 12.0, -50.0, 2.0),
        road("乙街", EW, 0.0, 12.0, 6.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap_err(),
        ["路段 #0（甲路）和路段 #1（乙街）交會成 L 字轉角，兩段都沒有蓋住整個路口"]
    );
}

#[test]
fn a_road_crossing_another_and_stopping_on_its_far_facade_is_rejected() {
    // 乙街從東邊穿過甲路，停在甲路西側的立面線（x −6）
    let segments = [
        road("甲路", NS, 0.0, 12.0, -50.0, 50.0),
        road("乙街", EW, 0.0, 12.0, -6.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap_err(),
        ["路段 #1（乙街）穿過路段 #0（甲路），停在它遠側的立面線上，要停在近側"]
    );
    // 比較寬的丙路從北邊穿過乙街，停在乙街南側的立面線（z 6）
    let segments = [
        road("丙路", NS, 0.0, 17.0, -50.0, 6.0),
        road("乙街", EW, 0.0, 12.0, -50.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap_err(),
        ["路段 #0（丙路）穿過路段 #1（乙街），停在它遠側的立面線上，要停在近側"]
    );
}

#[test]
fn a_carriageway_crossing_a_pedestrian_street_and_stopping_on_its_far_facade_is_rejected() {
    // 甲路從北邊穿過步道（徒步街），停在步道南側的立面線（z 5）：照穿過畫，車行道會橫過整條步道、
    // 在建築線前斷頭；停在近側（z −5）才是接到步道為止
    let segments = [
        road("甲路", NS, 0.0, 12.0, -50.0, 5.0),
        paved("步道", EW, 0.0, 10.0, -50.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap_err(),
        ["路段 #0（甲路）穿過路段 #1（步道），停在它遠側的立面線上，要停在近側"]
    );
}

#[test]
fn a_pedestrian_street_may_stop_on_the_far_facade() {
    // 徒步街沒有車行道，穿過去停在遠側和停在近側畫出來一樣：當成穿過
    let segments = [
        road("甲路", NS, 0.0, 12.0, -50.0, 50.0),
        paved("步道", EW, 0.0, 10.0, -6.0, 50.0),
    ];
    assert_eq!(
        find_crossings(&segments).unwrap(),
        [Crossing {
            main: 0,
            other: 1,
            entry: Entry::Through
        }]
    );
}

#[test]
fn loading_reports_shapes_that_cannot_be_laid_out() {
    // 測試地圖的東路往南只到 z 50，停在南街（z 42～58）的路面中間
    assert_osm_error(
        |osm| osm.roads[1].to = 50.0,
        "路段 #1（東路）停在路段 #3（南街）的路面中間",
    );
}
